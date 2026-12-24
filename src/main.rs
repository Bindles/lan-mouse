use env_logger::Env;
use input_capture::InputCaptureError;
use input_emulation::InputEmulationError;
use lan_mouse::{
    capture_test,
    config::{self, Command, Config, ConfigError},
    emulation_test,
    service::{Service, ServiceError},
};
use lan_mouse_cli::CliError;
#[cfg(feature = "gtk")]
use lan_mouse_gtk::GtkError;
use lan_mouse_ipc::{IpcError, IpcListenerCreationError};
#[cfg(feature = "gtk")]
use std::process::Child;
use std::{
    future::Future,
    io,
    process::{self},
};
use thiserror::Error;
use tokio::task::LocalSet;

#[derive(Debug, Error)]
enum LanMouseError {
    #[error(transparent)]
    Service(#[from] ServiceError),
    #[error(transparent)]
    IpcError(#[from] IpcError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Capture(#[from] InputCaptureError),
    #[error(transparent)]
    Emulation(#[from] InputEmulationError),
    #[cfg(feature = "gtk")]
    #[error(transparent)]
    Gtk(#[from] GtkError),
    #[error(transparent)]
    Cli(#[from] CliError),
}

fn main() {
    // A closed stdout pipe (for example `lan-mouse status | head`) must end the
    // process normally instead of panicking; release builds use panic = "abort".
    #[cfg(unix)]
    unsafe {
        let _ = libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }

    // init logging
    let env = Env::default().filter_or(
        "LAN_MOUSE_LOG_LEVEL",
        "warn,lan_mouse=info,input_capture=info,input_emulation=info",
    );
    env_logger::init_from_env(env);

    #[cfg(windows)]
    if std::env::args_os().nth(1).as_deref() == Some("win-svc".as_ref()) {
        if let Err(error) = lan_mouse::windows_service::run_dispatch() {
            log::error!("{error}");
            process::exit(1);
        }
        return;
    }

    if let Err(e) = run() {
        log::error!("{e}");
        process::exit(1);
    }
}

fn run() -> Result<(), LanMouseError> {
    let config = config::Config::new()?;
    match config.command() {
        Some(command) => {
            match command {
                Command::TestEmulation(args) => run_async(emulation_test::run(config, args))?,
                Command::TestCapture(args) => run_async(capture_test::run(config, args))?,
                Command::Cli(cli_args) => run_async(lan_mouse_cli::run(cli_args))?,
                Command::Start => lan_mouse::start::run(&config).map_err(io::Error::other)?,
                #[cfg(target_os = "linux")]
                Command::Wake => lan_mouse::wake::run(&config).map_err(io::Error::other)?,
                Command::Handoff(args) => lan_mouse::handoff::run(args, &config)
                    .map_err(|e| io::Error::other(e.to_string()))?,
                Command::Door(args) => match lan_mouse::door::run_cli(&config, args) {
                    Ok(()) => {}
                    Err(e) => {
                        eprintln!("{e}");
                        process::exit(1);
                    }
                },
                Command::Input(args) => match lan_mouse::input::run(&config, args) {
                    Ok(()) => {}
                    Err(e) => {
                        eprintln!("{e}");
                        process::exit(1);
                    }
                },
                Command::LayerWatch => {
                    lan_mouse::layer::watch(&config).map_err(io::Error::other)?
                }
                Command::Status(args) => run_async(run_status(config, args))?,
                Command::Note(args) => run_async(lan_mouse_cli::note(args.text))?,
                Command::Send(args) => match run_bus(lan_mouse::bus::send(args)) {
                    Ok(()) => {}
                    Err(e) => {
                        eprintln!("{}", e.message);
                        process::exit(e.code as i32);
                    }
                },
                Command::Listen(args) => match run_bus(lan_mouse::bus::listen(args)) {
                    Ok(()) => {}
                    Err(e) => {
                        eprintln!("{}", e.message);
                        process::exit(e.code as i32);
                    }
                },
                Command::Messages(args) => lan_mouse::desk::run(args).map_err(io::Error::other)?,
                Command::Game(args) => {
                    run_async(
                        async move { lan_mouse::game::run(args).await.map_err(io::Error::other) },
                    )?
                }
                Command::Extras(args) => lan_mouse::extras::run(args).map_err(io::Error::other)?,
                Command::Keys(args) => {
                    run_async(
                        async move { lan_mouse::keys::run(args).await.map_err(io::Error::other) },
                    )?
                }
                Command::Options(args) => {
                    lan_mouse::options::run(args).map_err(io::Error::other)?
                }
                Command::Hotkey(args) => run_async(async move {
                    lan_mouse::hotkey::run(args).await.map_err(io::Error::other)
                })?,
                Command::Switch(args) => run_async(async move {
                    lan_mouse::switch::run(args).await.map_err(io::Error::other)
                })?,
                Command::Discover(args) => {
                    lan_mouse::discover::run(&config, args).map_err(io::Error::other)?
                }
                Command::Center(args) => lan_mouse::center::run(args).map_err(io::Error::other)?,
                Command::Phone(args) => {
                    let dir = config
                        .config_path()
                        .parent()
                        .map(std::path::Path::to_path_buf)
                        .unwrap_or_else(|| std::path::PathBuf::from("."));
                    lan_mouse::phone::run(args, &dir).map_err(io::Error::other)?;
                }
                Command::Helper(args) => {
                    let dir = config
                        .config_path()
                        .parent()
                        .map(std::path::Path::to_path_buf)
                        .unwrap_or_else(|| std::path::PathBuf::from("."));
                    lan_mouse::helper::run(args, &dir).map_err(io::Error::other)?;
                }
                Command::InstallOn(args) => lan_mouse::install::run_install(&config, args, false)
                    .map_err(io::Error::other)?,
                Command::UpdateOn(args) => lan_mouse::install::run_install(&config, args, true)
                    .map_err(io::Error::other)?,
                #[cfg(windows)]
                Command::Install => lan_mouse::windows::install().map_err(io::Error::other)?,
                #[cfg(windows)]
                Command::Uninstall => lan_mouse::windows::uninstall().map_err(io::Error::other)?,
                #[cfg(windows)]
                Command::WinSvc => {
                    lan_mouse::windows_service::run_dispatch().map_err(io::Error::other)?
                }
                Command::Daemon => {
                    // if daemon is specified we run the service
                    match run_async(run_service(config)) {
                        Err(LanMouseError::Service(ServiceError::IpcListen(
                            IpcListenerCreationError::AlreadyRunning,
                        ))) => log::info!("service already running!"),
                        r => r?,
                    }
                }
            }
        }
        None => {
            //  otherwise start the service as a child process and
            //  run a frontend
            #[cfg(feature = "gtk")]
            {
                // Only spawn a new daemon if one isn't already running
                let mut service = if lan_mouse_ipc::is_service_running() {
                    log::info!("daemon already running, connecting to existing instance");
                    None
                } else {
                    Some(start_service()?)
                };
                let res = lan_mouse_gtk::run(config::local_commit());
                if let Some(ref mut service) = service {
                    #[cfg(unix)]
                    {
                        // on unix we give the service a chance to terminate gracefully
                        let pid = service.id() as libc::pid_t;
                        unsafe {
                            libc::kill(pid, libc::SIGINT);
                        }
                        service.wait()?;
                    }
                    service.kill()?;
                }
                res?;
            }
            #[cfg(not(feature = "gtk"))]
            {
                // run daemon if gtk is diabled
                match run_async(run_service(config)) {
                    Err(LanMouseError::Service(ServiceError::IpcListen(
                        IpcListenerCreationError::AlreadyRunning,
                    ))) => log::info!("service already running!"),
                    r => r?,
                }
            }
        }
    }

    Ok(())
}

fn run_bus<F>(f: F) -> Result<(), lan_mouse::bus::BusError>
where
    F: Future<Output = Result<(), lan_mouse::bus::BusError>>,
{
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .expect("tokio runtime");
    runtime.block_on(LocalSet::new().run_until(f))
}

fn run_async<F, E>(f: F) -> Result<(), LanMouseError>
where
    F: Future<Output = Result<(), E>>,
    LanMouseError: From<E>,
{
    // create single threaded tokio runtime
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;

    // run async event loop
    Ok(runtime.block_on(LocalSet::new().run_until(f))?)
}

#[cfg(feature = "gtk")]
fn start_service() -> Result<Child, io::Error> {
    let child = process::Command::new(lan_mouse::current_exe()?)
        .args(std::env::args().skip(1))
        .arg("daemon")
        .spawn()?;
    Ok(child)
}

async fn run_status(config: Config, args: config::StatusArgs) -> Result<(), io::Error> {
    lan_mouse::status::run(&config, args)
        .await
        .map_err(io::Error::other)
}

async fn run_service(config: Config) -> Result<(), ServiceError> {
    let release_bind = config.release_bind();
    let config_path = config.config_path().to_owned();
    let input_sharing = config.input_sharing_enabled();
    #[cfg(windows)]
    lan_mouse::handoff::windows::write_daemon_marker(&config_path);
    let mut service = Service::new(config).await?;
    #[cfg(windows)]
    if input_sharing {
        if let Err(e) = lan_mouse::hotkey::start_windows_listener() {
            log::warn!("could not start the Windows F1 listener: {e}");
        }
    }
    if input_sharing {
        log::info!("Input sharing: ON. Keyboard and mouse can move between PCs");
    } else {
        log::info!(
            "Input sharing: OFF. Keyboard and mouse stay on this PC; layer, door and clipboard run"
        );
    }
    if lan_mouse::extras::is_on() {
        let by = lan_mouse::extras::turned_on_by().unwrap_or_else(|| "unknown".into());
        log::info!("Window handoff: ON. Transfer mode is ON (turned on by {by})");
        if let Some(dir) = config_path.parent() {
            lan_mouse::phone::spawn_server(dir, false);
        }
    } else {
        log::info!(
            "Window handoff: OFF. Clipboard sharing runs; files, messages and phone page are off"
        );
    }
    log::info!("using config: {config_path:?}");
    log::info!("Press {release_bind:?} to release the mouse");
    service.run().await?;
    log::info!("service exited!");
    Ok(())
}
