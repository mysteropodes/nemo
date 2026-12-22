//! Private MCP revision barrier. Native state remains the sole document authority.
use crate::application_mcp::NativeApplicationError;
use crate::native_dispatch::{spawn_export_pump, NativeDispatch, NativeState};
use native_engine::{commands::OpacityRequest, protocol::OP_JOB_EXPORT_PNG_BEGIN};
use nemo_mcp::{
    contract::{NativeApplicationRequest, NativeApplicationResponse, NATIVE_API_VERSION},
    wire,
};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{io::AsyncReadExt, net::TcpStream, sync::oneshot};

#[path = "native_font_dispatch.rs"]
mod font_dispatch;
use font_dispatch::{invoke_font, FontPhase};

#[path = "native_raster_image_dispatch.rs"]
mod image_dispatch;
use image_dispatch::{invoke_image, is_image_import, ImagePhase};
#[path = "native_video_link_dispatch.rs"]
mod video_dispatch;
use video_dispatch::{invoke_video, is_video_link, VideoPhase};

#[path = "native_import_batch_dispatch.rs"]
mod import_batch_dispatch;
use import_batch_dispatch::{invoke_import_batch, is_import_batch_sources, ImportBatchPhase};
enum ResourcePhase<'a> {
    Regular,
    Font(FontPhase<'a>),
    Image(ImagePhase<'a>),
    Video(VideoPhase<'a>),
    ImportBatch(ImportBatchPhase<'a>),
}

#[path = "native_revision_dispatch.rs"]
mod dispatch_core;

#[path = "native_object_motion_finalize.rs"]
mod motion_finalize;
#[path = "native_object_preview_route.rs"]
mod object_preview_route;
pub(crate) use object_preview_route::{HeldEdit, HeldSelections};
use motion_finalize::MotionReservation;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RevisionBinding {
    instance_id: String,
    document_id: String,
    lifecycle_generation: u64,
    content_revision: u64,
    subscription_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RevisionEvent {
    instance_id: String,
    document_id: String,
    lifecycle_generation: u64,
    from_revision: u64,
    to_revision: u64,
    request_id: String,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum RevisionControl {
    Binding,
    Subscribe {
        binding: RevisionBinding,
    },
    Acknowledge {
        #[serde(rename = "subscriptionId")]
        subscription_id: String,
        event: RevisionEvent,
    },
    Disconnect {
        #[serde(rename = "subscriptionId")]
        subscription_id: String,
    },
}

struct PendingRevision {
    event: RevisionEvent,
    sender: Option<oneshot::Sender<()>>,
    acknowledged: bool,
    failed: bool,
}

#[derive(Default)]
struct RevisionState {
    identity: Option<(u64, String)>,
    subscriber: Option<RevisionBinding>,
    pending: Option<PendingRevision>,
    motion_reservation: Option<MotionReservation>,
}

#[derive(Clone, Default)]
pub(super) struct RevisionSync(
    Arc<Mutex<RevisionState>>,
    Arc<tokio::sync::Notify>,
    Arc<std::sync::atomic::AtomicU64>, // the commands asked for, each counted before it waits for the owner
);

pub(super) struct Delivery {
    pub(super) response: NativeApplicationResponse,
    notification: Option<(RevisionEvent, oneshot::Receiver<()>)>,
}

impl RevisionState {
    // The original event construction is shared verbatim by command dispatch
    // and trusted retained-effects completion. It never releases its own ACK.
    fn begin_event(&mut self, event: RevisionEvent) -> (RevisionEvent, oneshot::Receiver<()>) {
        let (sender, receiver) = oneshot::channel();
        self.pending = Some(PendingRevision {
            event: event.clone(),
            sender: Some(sender),
            acknowledged: false,
            failed: false,
        });
        (event, receiver)
    }
    fn reconcile(&mut self, generation: u64, document: &str) {
        let identity = (generation, document.to_owned());
        if self.identity.as_ref() != Some(&identity) {
            *self = Self {
                identity: Some(identity),
                ..Self::default()
            };
        }
    }
}

impl RevisionSync {
    pub(super) fn invalidate(&self) -> Option<String> {
        let mut state = self.0.lock().ok()?;
        let subscriber = state
            .subscriber
            .take()
            .map(|binding| binding.subscription_id);
        *state = RevisionState::default(); // Drops the old waiter before a later generation can register.
        self.1.notify_waiters();
        subscriber
    }

    pub(super) fn control(
        &self,
        native: &NativeState,
        request: RevisionControl,
    ) -> Result<serde_json::Value, String> {
        let authority = native
            .lock()
            .map_err(|_| "native application lock unavailable")?;
        let mut state = self
            .0
            .lock()
            .map_err(|_| "native revision lock unavailable")?;
        if let RevisionControl::Disconnect { subscription_id } = &request {
            if state
                .subscriber
                .as_ref()
                .map(|binding| &binding.subscription_id)
                != Some(subscription_id)
            {
                return Err("native revision subscriber is stale".into());
            }
            state.subscriber = None;
            if let Some(pending) = state.pending.as_mut() {
                pending.failed = true;
                pending.sender = None;
            }
            self.1.notify_waiters();
            return Ok(serde_json::Value::Null);
        }
        let (generation, application) = authority
            .active()
            .ok_or("native application is unavailable")?;
        state.reconcile(generation, application.document_id());
        let current = RevisionBinding {
            instance_id: application.instance_id().into(),
            document_id: application.document_id().into(),
            lifecycle_generation: generation,
            content_revision: application.content_revision(),
            subscription_id: uuid::Uuid::new_v4().to_string(),
        };
        match request {
            RevisionControl::Binding => {
                serde_json::to_value(current).map_err(|error| error.to_string())
            }
            RevisionControl::Subscribe { binding } => {
                let expected = RevisionBinding {
                    subscription_id: binding.subscription_id.clone(),
                    ..current
                };
                if binding != expected
                    || binding.subscription_id.is_empty()
                    || binding.subscription_id.len() > 128
                {
                    return Err("native revision subscription binding is stale or malformed".into());
                }
                if state.subscriber.is_some() || state.pending.is_some() {
                    return Err("native revision subscription is occupied or indeterminate; release before re-entry".into());
                }
                state.subscriber = Some(binding.clone());
                self.1.notify_waiters();
                serde_json::to_value(binding).map_err(|error| error.to_string())
            }
            RevisionControl::Acknowledge {
                subscription_id,
                event,
            } => {
                let binding = state
                    .subscriber
                    .as_ref()
                    .ok_or("native revision subscriber is absent")?;
                if subscription_id != binding.subscription_id
                    || event.instance_id != current.instance_id
                    || event.document_id != current.document_id
                    || event.lifecycle_generation != generation
                    || event.to_revision != current.content_revision
                {
                    return Err("native revision acknowledgment identity is stale".into());
                }
                let pending = state
                    .pending
                    .as_mut()
                    .ok_or("native revision acknowledgment has no pending event")?;
                if pending.event != event || pending.failed || pending.acknowledged {
                    return Err(
                        "native revision acknowledgment is duplicate or out of order".into(),
                    );
                }
                pending.acknowledged = true;
                if pending
                    .sender
                    .take()
                    .ok_or("native revision waiter is absent")?
                    .send(())
                    .is_err()
                {
                    pending.failed = true;
                    self.1.notify_waiters();
                    return Err(
                        "native revision waiter was disconnected; synchronization is indeterminate"
                            .into(),
                    );
                }
                Ok(serde_json::Value::Null)
            }
            RevisionControl::Disconnect { .. } => unreachable!(),
        }
    }

    pub(super) fn dispatch(
        &self,
        instance: &str,
        native: &NativeState,
        request: NativeApplicationRequest,
        external: bool,
    ) -> Result<Delivery, String> {
        request.validate().map_err(|error| error.to_string())?;
        self.dispatch_admitted(instance, native, request, external, false)
    }

    pub(super) fn dispatch_object(
        &self,
        instance: &str,
        native: &NativeState,
        admitted: crate::application_mcp::object_client::AdmittedObjectRequest,
        external: bool,
    ) -> Result<Delivery, String> {
        self.dispatch_admitted(instance, native, admitted.into_request(), external, true)
    }

    fn settle(&self, native: &NativeState, event: &RevisionEvent, acknowledged: bool) -> bool {
        let Ok(authority) = native.lock() else {
            return false;
        };
        let Ok(mut state) = self.0.lock() else {
            return false;
        };
        let live = authority.active().is_some_and(|(generation, application)| {
            generation == event.lifecycle_generation
                && application.document_id() == event.document_id
                && application.content_revision() == event.to_revision
        });
        let Some(pending) = state
            .pending
            .as_mut()
            .filter(|pending| pending.event == *event)
        else {
            return false;
        };
        if live && acknowledged && pending.acknowledged && !pending.failed {
            state.pending = None;
            self.1.notify_waiters();
            true
        } else {
            pending.failed = true;
            pending.sender = None;
            self.1.notify_waiters();
            false
        }
    }
}

fn invoke_dispatch(
    application: &mut dyn NativeDispatch,
    request: &NativeApplicationRequest,
) -> Result<NativeApplicationResponse, String> {
    if is_image_import(request) {
        return invoke_image(application, request, ImagePhase::Regular)?
            .ok_or_else(|| "native image source requires async scoped dispatch".into());
    }
    if is_video_link(request) {
        return invoke_video(application, request, VideoPhase::Regular)?
            .ok_or_else(|| "native video source requires async scoped dispatch".into());
    }
    if request.operation == "command.document.object.asset.attach" {
        return Ok(unavailable(
            request,
            &request.instance_id,
            application.content_revision(),
            "catalog-only image attach source route is unavailable",
            false,
        ));
    }
    if request.operation == crate::application_mcp::font_source::IMPORT {
        return invoke_font(application, request, FontPhase::Regular)?
            .ok_or_else(|| "font source requires async application dispatch".into());
    }
    let native_request: OpacityRequest =
        serde_json::from_value(serde_json::to_value(request).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    if request.operation == "command.document.object.asset.remove" {
        let owner = application
            .as_any_mut()
            .downcast_mut::<crate::native_dispatch::NativeObjectHost>()
            .ok_or("native asset removal owner unavailable")?;
        return match owner.remove_asset(&native_request) {
            Ok(response) => serde_json::from_value(
                serde_json::to_value(response).map_err(|error| error.to_string())?,
            )
            .map_err(|error| error.to_string()),
            Err(code) => serde_json::from_value(serde_json::json!({
                "apiVersion": NATIVE_API_VERSION,
                "requestId": request.request_id,
                "instanceId": owner.instance_id(),
                "documentId": owner.document_id(),
                "contentRevision": owner.content_revision(),
                "ok": false,
                "error": {"code": code, "message": "Native asset removal refused."}
            }))
            .map_err(|error| error.to_string()),
        };
    }
    let response = if request.operation == crate::application_mcp::font_source::QUERY {
        application
            .as_any_mut()
            .downcast_mut::<crate::native_dispatch::NativeObjectHost>()
            .ok_or("native font owner unavailable")?
            .font_read(&native_request)?
    } else {
        application.dispatch(native_request)?
    };
    serde_json::from_value(serde_json::to_value(response).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())
}

fn unavailable(
    request: &NativeApplicationRequest,
    instance: &str,
    revision: u64,
    message: &str,
    committed: bool,
) -> NativeApplicationResponse {
    NativeApplicationResponse {
        api_version: NATIVE_API_VERSION,
        request_id: request.request_id.clone(),
        instance_id: instance.into(),
        document_id: request.document_id.clone(),
        content_revision: revision,
        ok: false,
        result: None,
        error: Some(NativeApplicationError {
            code: "unavailable".into(),
            message: message.into(),
            details: Some(
                serde_json::json!({"disposition": if committed { "indeterminate" } else { "notDispatched" }, "committed": committed, "retryExecution": false}),
            ),
        }),
    }
}

pub(super) async fn serve_native(
    stream: &mut TcpStream,
    instance: &str,
    native: &NativeState,
    sync: &RevisionSync,
    request: NativeApplicationRequest,
    emit: impl FnOnce(RevisionEvent) -> Result<(), String>,
    timeout: Duration,
) -> Result<(), String> {
    serve_native_scoped(stream, instance, native, sync, request, emit, timeout, None).await
}

pub(super) async fn serve_native_scoped(
    stream: &mut TcpStream,
    instance: &str,
    native: &NativeState,
    sync: &RevisionSync,
    request: NativeApplicationRequest,
    emit: impl FnOnce(RevisionEvent) -> Result<(), String>,
    timeout: Duration,
    allowed: Option<crate::application_mcp::image_source::ImageReadPermission>,
) -> Result<(), String> {
    let mut byte = [0u8; 1];
    match stream.try_read(&mut byte) {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
        _ => return Err("native connection cancelled before dispatch".into()),
    }
    let mut delivery = tokio::select! {
        biased;
        _ = stream.read(&mut byte) => return Err("native connection cancelled before publication".into()),
        result = sync.dispatch_scoped(instance, native, request.clone(), true, allowed) => result?,
    };
    if let Some((event, receiver)) = delivery.notification {
        let acknowledged = if emit(event.clone()).is_ok() {
            tokio::select! {
                result = receiver => result.is_ok(),
                _ = stream.read(&mut byte) => false,
                _ = tokio::time::sleep(timeout) => false,
            }
        } else {
            false
        };
        if !sync.settle(native, &event, acknowledged) {
            delivery.response = unavailable(&request, instance, event.to_revision,
                "native command committed but consumer synchronization is indeterminate; do not execute again; release before re-entry", true);
        }
    }
    wire::write_native_response(stream, &delivery.response, &request)
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
pub(super) fn dispatch_native(
    instance: &str,
    native: &NativeState,
    request: NativeApplicationRequest,
) -> Result<NativeApplicationResponse, String> {
    RevisionSync::default()
        .dispatch(instance, native, request, false)
        .map(|delivery| delivery.response)
}

#[cfg(test)]
#[path = "native_revision_sync_tests.rs"]
mod tests;

#[cfg(test)]
mod refusal_tests {
    use super::*;
    use crate::{application_mcp::ApplicationMcp, native_dispatch::TerminalPump};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn refusal_propagates_without_envelope_retry_revision_or_notification() {
        let calls = Arc::new(AtomicUsize::new(0));
        let mut owner = TerminalPump(calls.clone());
        let request = serde_json::from_value(serde_json::json!({
            "apiVersion":2,"requestId":"refused","instanceId":"pump-fixture",
            "documentId":"document-fixture","expectedRevision":0,"operation":"command.document.apply",
            "payload":{"command":"layer.opacity.set","stableTarget":{"layerUid":"layer"},"value":25}
        })).unwrap();
        assert_eq!(
            invoke_dispatch(&mut owner, &request).unwrap_err(),
            "terminal pump has no document dispatcher"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let mut state = ApplicationMcp::default();
        state.instance_id = "pump-fixture".into();
        let reservation = state.reserve_native_install().unwrap();
        let generation = reservation.generation();
        state.install_dispatch(generation, Box::new(owner)).unwrap();
        assert_eq!(
            state
                .revisions
                .dispatch(state.instance_id(), &state.native, request.clone(), false)
                .err()
                .unwrap(),
            "terminal pump has no document dispatcher"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(state.revisions.0.lock().unwrap().pending.is_none());
        let authority = state.native.lock().unwrap();
        let (current, owner) = authority.active().unwrap();
        assert_eq!(current, generation);
        assert_eq!(owner.content_revision(), 0);
        assert_eq!(owner.document_id(), "document-fixture");
        drop(authority);
        for (field, invalid) in [
            ("requestId", serde_json::json!("bad id")),
            ("instanceId", serde_json::json!("")),
            ("documentId", serde_json::json!("x".repeat(129))),
        ] {
            let mut value = serde_json::to_value(&request).unwrap();
            value[field] = invalid;
            assert!(state
                .dispatch_native(serde_json::from_value(value).unwrap())
                .is_err());
            assert_eq!(
                calls.load(Ordering::SeqCst),
                2,
                "invalid external identity reached owner"
            );
        }
    }
}
