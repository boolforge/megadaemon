fn run(args: &[String]) -> i32 {
    let msg = if !args.is_empty() { &args[0] } else { "" };

    for i in 1..=12 {
        if let Ok(err_add) = fs::File::create("/tmp/git-add.err") {
            let mut add_cmd = Command::new("git");
            add_cmd.arg("add").arg("--");
            if args.len() > 1 {
                add_cmd.args(&args[1..]);
            }
            let _ = add_cmd.stderr(err_add).status();
        }

        if let Ok(err_commit) = fs::File::create("/tmp/git-commit.err") {
            let commit_status = Command::new("git")
                .args(&[
                    "commit",
                    "-m",
                    msg,
                    "-m",
                    "Co-Authored-By: Mavis <mavis@agy.internal>",
                ])
                .stderr(err_commit)
                .status();

            if let Ok(status) = commit_status {
                if status.success() {
                    println!("COMMIT OK (intento {})", i);
                    return 0;
                }
            }
        }

        let grep_status = Command::new("grep")
            .args(&["-q", "nothing to commit", "/tmp/git-commit.err"])
            .status();

        if let Ok(status) = grep_status {
            if status.success() {
                println!("nada que commitear");
                return 0;
            }
        }

        let _ = Command::new("sleep").arg("3").status();
    }

    println!("FALLO tras 12 intentos");

    if let Ok(mut cat) = Command::new("cat")
        .args(&["/tmp/git-add.err", "/tmp/git-commit.err"])
        .stdout(std::process::Stdio::piped())
        .spawn()
    {
        if let Some(cat_stdout) = cat.stdout.take() {
            if let Ok(mut tail) = Command::new("tail").arg("-5").stdin(cat_stdout).spawn() {
                let _ = tail.wait();
            }
        }
        let _ = cat.wait();
    }

    1
}
