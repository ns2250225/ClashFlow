#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core_runner;
mod installer;
mod pipe_server;

use anyhow::Result;
use core_runner::CoreRunner;
use clashflow_common::{SERVICE_NAME, ServiceRequest, send_pipe_request};
use pipe_server::{ShutdownSignal, run_pipe_server};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(windows)]
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

#[cfg(windows)]
define_windows_service!(ffi_service_main, service_main);

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("run");

    match cmd {
        "install" => {
            let core_arg = parse_flag(&args, "--core")
                .or_else(|| parse_flag(&args, "--mihomo"))
                .map(PathBuf::from);
            let wintun_arg = parse_flag(&args, "--wintun").map(PathBuf::from);
            installer::install_service(core_arg, wintun_arg)
        }
        "uninstall" => installer::uninstall_service(),
        "start" => installer::start_existing_service(),
        "restore-dns" => {
            let restored = core_runner::restore_stranded_loopback_dns()?;
            println!("已恢复系统 DNS 接口: {}", restored.join(", "));
            Ok(())
        }
        "status" => {
            match send_pipe_request(&ServiceRequest::Ping) {
                Ok(resp) => {
                    println!("{}", serde_json::to_string_pretty(&resp)?);
                }
                Err(err) => {
                    eprintln!("服务未运行或不可达: {err}");
                    std::process::exit(1);
                }
            }
            Ok(())
        }
        "console" | "--console" => {
            tracing::info!("以控制台调试模式启动 ClashFlow TUN 服务...");
            let runner = Arc::new(CoreRunner::new(false));
            let shutdown = Arc::new(ShutdownSignal::new()?);
            run_pipe_server(runner, shutdown)
        }
        "run" | _ => {
            #[cfg(windows)]
            {
                service_dispatcher::start(SERVICE_NAME, ffi_service_main)?;
                Ok(())
            }
            #[cfg(not(windows))]
            {
                anyhow::bail!("仅支持 Windows 服务模式");
            }
        }
    }
}

fn parse_flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
}

#[cfg(windows)]
fn service_main(_arguments: Vec<OsString>) {
    if let Err(err) = run_windows_service() {
        tracing::error!("ClashFlowService 运行出错: {err:#}");
    }
}

#[cfg(windows)]
fn run_windows_service() -> Result<()> {
    let shutdown = Arc::new(ShutdownSignal::new()?);
    let shutdown_for_handler = Arc::clone(&shutdown);

    let status_handle =
        service_control_handler::register(SERVICE_NAME, move |control_event| match control_event {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                shutdown_for_handler.trigger();
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        })?;

    status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: std::time::Duration::default(),
        process_id: None,
    })?;

    let runner = Arc::new(CoreRunner::new(true));
    let result = run_pipe_server(runner, shutdown);

    let _ = status_handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Stopped,
        controls_accepted: ServiceControlAccept::empty(),
        exit_code: if result.is_ok() {
            ServiceExitCode::Win32(0)
        } else {
            ServiceExitCode::Win32(1)
        },
        checkpoint: 0,
        wait_hint: std::time::Duration::default(),
        process_id: None,
    });

    result
}
