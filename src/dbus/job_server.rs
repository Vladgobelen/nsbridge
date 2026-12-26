//! D-Bus сервис `org.kde.JobViewServer` / `org.kde.kuiserver` (подавляет fallback-окно прогресса KIO/Dolphin).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use zbus::object_server::SignalEmitter;
use zbus::{interface, Connection, ObjectServer, OwnedObjectPath, OwnedVariant};

static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(1);

pub struct JobViewServer;

#[interface(name = "org.kde.JobViewServer")]
impl JobViewServer {
    #[zbus(name = "requestView")]
    async fn request_view(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        _app_name: String,
        _app_icon_name: String,
        _capabilities: i32,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let id = NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed);
        let path_str = format!("/org/kde/JobViewServer/JobView_{id}");
        let obj_path = OwnedObjectPath::try_from(path_str)
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        server.at(&obj_path, JobViewObject).await?;
        Ok(obj_path)
    }
}

pub struct JobViewServerV2;

#[interface(name = "org.kde.JobViewServerV2")]
impl JobViewServerV2 {
    #[zbus(name = "requestView")]
    async fn request_view(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        _desktop_file_name: String,
        _app_icon_name: String,
        _capabilities: i32,
        _hints: HashMap<String, OwnedVariant>,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let id = NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed);
        let path_str = format!("/org/kde/JobViewServer/JobView_{id}");
        let obj_path = OwnedObjectPath::try_from(path_str)
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        server.at(&obj_path, JobViewObject).await?;
        Ok(obj_path)
    }
}

pub struct JobViewObject;

#[interface(name = "org.kde.JobViewV2")]
impl JobViewObject {
    async fn terminate(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: zbus::message::Header<'_>,
        _error_message: String,
    ) -> zbus::fdo::Result<()> {
        if let Some(p) = header.path() {
            let _ = server.remove::<JobViewObject, _>(p).await;
        }
        Ok(())
    }

    #[zbus(name = "setSuspended")]
    async fn set_suspended(&self, _suspended: bool) {}

    #[zbus(name = "setTotalAmount")]
    async fn set_total_amount(&self, _amount: u64, _unit: String) {}

    #[zbus(name = "setProcessedAmount")]
    async fn set_processed_amount(&self, _amount: u64, _unit: String) {}

    #[zbus(name = "setPercent")]
    async fn set_percent(&self, _percent: u32) {}

    #[zbus(name = "setSpeed")]
    async fn set_speed(&self, _bytes_per_second: u64) {}

    #[zbus(name = "setInfoMessage")]
    async fn set_info_message(&self, _message: String) {}

    #[zbus(name = "setDescriptionField")]
    async fn set_description_field(&self, _number: u32, _name: String, _value: String) -> bool {
        true
    }

    #[zbus(name = "clearDescriptionField")]
    async fn clear_description_field(&self, _number: u32) {}

    #[zbus(name = "setDestUrl")]
    async fn set_dest_url(&self, _dest_url: OwnedVariant) {}

    #[zbus(name = "setError")]
    async fn set_error(&self, _error_code: u32) {}

    #[zbus(signal, name = "suspendRequested")]
    async fn suspend_requested(ctxt: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "resumeRequested")]
    async fn resume_requested(ctxt: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal, name = "cancelRequested")]
    async fn cancel_requested(ctxt: &SignalEmitter<'_>) -> zbus::Result<()>;
}

pub async fn register(conn: &Connection) -> Result<(), String> {
    conn.object_server()
        .at("/JobViewServer", JobViewServer)
        .await
        .map_err(|e| format!("at /JobViewServer v1 failed: {e}"))?;
    conn.object_server()
        .at("/JobViewServer", JobViewServerV2)
        .await
        .map_err(|e| format!("at /JobViewServer v2 failed: {e}"))?;
    conn.request_name("org.kde.JobViewServer")
        .await
        .map_err(|e| format!("request_name org.kde.JobViewServer failed: {e}"))?;
    conn.request_name("org.kde.kuiserver")
        .await
        .map_err(|e| format!("request_name org.kde.kuiserver failed: {e}"))?;
    Ok(())
}
