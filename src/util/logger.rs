use log::LevelFilter;

pub fn init_with_level(default_level: LevelFilter) {
    use env_logger::Builder;
    use std::io::Write;

    // 如果环境变量已设置 RUST_LOG，则优先使用它。否则，使用调用者提供的默认级别。
    if std::env::var_os("RUST_LOG").is_none() {
        unsafe {
            std::env::set_var("RUST_LOG", default_level.to_string());
        }
    }

    let mut builder = Builder::from_env("RUST_LOG");
    builder.format(|buf, record| {
        let ts = chrono::Local::now().format("%m-%d %H:%M:%S");
        writeln!(buf, "{} [{}] {}", ts, record.level(), record.args())
    });

    let _ = builder.try_init();
}

pub fn init() {
    init_with_level(LevelFilter::Info);
}
