fn recovery_barrier(stage: &str) {
    if std::env::var("LAB_STOP").as_deref() != Ok(stage) {
        return;
    }
    std::fs::write("marker.tmp", stage).unwrap();
    std::fs::rename("marker.tmp", "marker").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(60));
    std::process::exit(87);
}
