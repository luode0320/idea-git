#[test]
fn a_request_for_a_newer_head_cancels_the_running_blame() {
    struct Cleanup {
        release: PathBuf,
        threads: Vec<std::thread::JoinHandle<()>>,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::write(&self.release, "");
            for thread in self.threads.drain(..) {
                let _ = thread.join();
            }
        }
    }

    let fx = Fixture::new();
    fx.commit("a.txt", "one\n", "first");
    let repo = std::sync::Arc::new(fx.repo());
    let path = fx.dir.join("a.txt");
    let parent = fx.dir.parent().unwrap();
    let started = parent.join("blame-started");
    let claimed = parent.join("blame-claimed");
    let release = parent.join("blame-release");
    let mut cleanup = Cleanup { release: release.clone(), threads: Vec::new() };
    let real = String::from_utf8(Command::new("sh").args(["-c", "command -v git"]).output().unwrap().stdout).unwrap();
    std::fs::write(
        &fx.wrapper,
        format!(
            "#!/bin/sh\ncase \" $* \" in *' blame '*)\n  if mkdir '{claimed}' 2>/dev/null; then\n    echo $$ > '{started}'\n    while [ ! -f '{release}' ]; do sleep 0.05; done\n  fi;;\nesac\nexec '{real}' \"$@\"\n",
            claimed = claimed.display(),
            started = started.display(),
            release = release.display(),
            real = real.trim(),
        ),
    )
    .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let (repo, path, tx) = (repo.clone(), path.clone(), tx.clone());
        cleanup.threads.push(std::thread::spawn(move || {
            let _ = tx.send(commits(&repo, &path, Some("one\ntwo\n")));
        }));
    }
    let startup_deadline = Instant::now() + Duration::from_secs(30);
    let pid = loop {
        if let Ok(text) = std::fs::read_to_string(&started)
            && let Ok(pid) = text.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(Instant::now() < startup_deadline, "旧 blame 未启动");
        std::thread::sleep(Duration::from_millis(20));
    };
    let second = fx.commit("a.txt", "one\ntwo\n", "second");
    let first = git(&fx.dir, &["rev-parse", "HEAD~"]);
    assert!(ide_core::process::process_alive(pid), "旧 blame 在新请求之前已退出");
    let deadline = Instant::now() + Duration::from_secs(4);
    cleanup.threads.push(std::thread::spawn(move || {
        let _ = tx.send(commits(&repo, &path, Some("one\ntwo\n")));
    }));
    for _ in 0..2 {
        let lines = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).expect("取消旧 blame 超时");
        assert_eq!(lines, [first.as_str(), second.as_str()]);
    }
    while let Some(thread) = cleanup.threads.pop() {
        thread.join().unwrap();
    }
    assert!(!ide_core::process::process_alive(pid), "旧 blame 未被终止");
}
