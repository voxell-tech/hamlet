//! The tools under the platform sandbox, on scratch worktrees.

use std::fs;
use std::time::{Duration, Instant};

use hamlet_os::fs::path::text;
use hamlet_sandbox::{AllLeftovers, Sandbox};
use hamlet_testing::Scratch;
use hamlet_testing::links::symlink;
use serde_json::{Value, json};

use super::{Network, Outcome, Place, Shells, ToolSession};

/// A worktree of its own in `scratch`, with no folder.
fn worktree(scratch: &Scratch) -> Place {
    let worktree = scratch.join("worktrees/home/0");
    fs::create_dir_all(&worktree).unwrap();
    Place {
        worktree,
        folder: None,
        also: Vec::new(),
        unconfined: false,
        realm: scratch.to_path_buf(),
        shared: Vec::new(),
    }
}

async fn call(
    place: &Place,
    network: Network,
    tool: &str,
    args: Value,
) -> Outcome {
    let secrets = ["sk-test-secret-42".to_owned()];
    let Value::Object(args) = args else {
        panic!("arguments are an object");
    };
    ToolSession::local(
        place.clone(),
        network,
        Sandbox::testing(),
        Shells::local(),
        AllLeftovers::default().of(1),
    )
    .run(&secrets, tool, &args, None)
    .await
}

#[tokio::test]
async fn a_tool_makes_the_worktree_it_works_in() {
    let scratch = Scratch::new("new-worktree");
    let place = Place {
        worktree: scratch.join("workers/7"),
        folder: None,
        also: Vec::new(),
        unconfined: false,
        realm: scratch.to_path_buf(),
        shared: Vec::new(),
    };
    assert!(!place.worktree.exists());
    let outcome = call(
        &place,
        Network::Closed,
        "write",
        json!({"path": "note.txt", "content": "kept\n"}),
    )
    .await;
    assert!(!outcome.error, "{outcome:?}");
    assert_eq!(
        fs::read_to_string(place.worktree.join("note.txt")).unwrap(),
        "kept\n"
    );
}

// It asserts confinement, or a hand tool started as `bash`, which
// only a sandbox provides.
#[cfg(unix)]
#[tokio::test]
async fn hand_tools_keep_declared_limits_environment_and_private_scratch()
 {
    let scratch = Scratch::new("hand-policy");
    let place = worktree(&scratch);
    let dir = scratch.join("tools/check");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("data"), "declared\n").unwrap();
    let manifest = |command: &str| {
        json!({
            "name":"check", "exec":["bash", "-c", command],
            "sandbox":{"env":{"CHOICE":"kept", "IGNORED":42},"limits":{"wall_secs":1}}
        })
    };
    fs::write(
        dir.join("manifest.json"),
        manifest(
            "cat data; echo \"$CHOICE:$IGNORED\"; printf sk-test-; \
             sleep 0.1; printf 'secret-42\\n'; echo \"$TMPDIR\"",
        )
        .to_string(),
    )
    .unwrap();
    let (a, b) = tokio::join!(
        call(&place, Network::Closed, "check", json!({})),
        call(&place, Network::Closed, "check", json!({}))
    );
    assert!(!a.error && !b.error, "{a:?} {b:?}");
    let prefix = "declared\nkept:\n[REDACTED]\n";
    let a_tmp = a.text.strip_prefix(prefix).unwrap().trim();
    let b_tmp = b.text.strip_prefix(prefix).unwrap().trim();
    assert_ne!(a_tmp, b_tmp);
    assert!(!std::path::Path::new(a_tmp).exists());
    assert!(!std::path::Path::new(b_tmp).exists());
    fs::write(
        dir.join("manifest.json"),
        manifest("sleep 3; echo should-not-run").to_string(),
    )
    .unwrap();
    let timed =
        call(&place, Network::Closed, "check", json!({})).await;
    assert!(timed.error);
    assert_eq!(timed.text, "\n[timed out after 1s]");
}

// It asserts confinement, or a hand tool started as `bash`, which
// only a sandbox provides.
#[cfg(unix)]
#[tokio::test]
async fn a_hand_tool_gets_its_argv_as_written_and_its_arguments_on_stdin()
 {
    let scratch = Scratch::new("hand-argv");
    let place = worktree(&scratch);
    let dir = scratch.join("tools/echo");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("manifest.json"),
        json!({
            "name":"echo",
            "exec":["bash", "-c", "printf '%s\\n' \"$1\"; cat", "bash", "it's \"quoted\" $HOME"],
            "parameters":{"type":"object","properties":{"say":{"type":"string"}}}
        })
        .to_string(),
    )
    .unwrap();
    let said =
        call(&place, Network::Closed, "echo", json!({"say": "it's"}))
            .await;
    assert!(!said.error, "{said:?}");
    assert_eq!(
        said.text,
        "it's \"quoted\" $HOME\n{\"say\":\"it's\"}"
    );
}

// It asserts confinement, or a hand tool started as `bash`, which
// only a sandbox provides.
#[cfg(unix)]
#[tokio::test]
async fn a_command_writes_only_in_its_house_and_reaches_the_network_only_with_leave()
 {
    let scratch = Scratch::new("tools-confined");
    let place = worktree(&scratch);
    let elsewhere = scratch.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();

    let own = call(
        &place,
        Network::Closed,
        "bash",
        json!({"command": "echo kept > note.txt; pwd -P"}),
    )
    .await;
    let outside = format!("echo x > {}/x", elsewhere.display());
    let away = call(
        &place,
        Network::Closed,
        "bash",
        json!({"command": outside}),
    )
    .await;
    let rejected = call(
        &place,
        Network::Closed,
        "bash",
        json!({"command": "touch /usr/hamlet-outside"}),
    )
    .await;

    assert_eq!(own.text, format!("{}\n", place.worktree.display()));
    assert!(!own.error);
    assert_eq!(
        fs::read_to_string(place.worktree.join("note.txt")).unwrap(),
        "kept\n"
    );
    assert!(rejected.error);
    assert!(rejected.text.ends_with(
        "\n[The sandbox lets a command write only inside the \
         workspace, which is its working directory. Use a relative \
         path there, not /tmp or another folder.]"
    ));
    assert_eq!(
        rejected.diagnostics[0].message,
        "Command exited with code 1"
    );
    assert_eq!(rejected.details.unwrap()["exitCode"], json!(1));
    assert!(away.error);
    assert!(!elsewhere.join("x").exists());

    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let reach = json!({
        "command": format!(
            "echo started; echo > /dev/tcp/127.0.0.1/{port} && echo reached"
        ),
    });
    let closed =
        call(&place, Network::Closed, "bash", reach.clone()).await;
    let open = call(&place, Network::Open, "bash", reach).await;
    assert!(closed.error);
    assert!(!closed.text.contains("reached"));
    // A Linux sandbox's network is its own: out, not to the host's
    // `localhost`.
    if Sandbox::testing().shares_host_network() {
        assert_eq!(open.text, "started\nreached\n");
    } else {
        assert!(open.error);
        assert!(open.text.contains("started"));
        assert!(!open.text.contains("reached"));
    }
}

// A shared folder not made yet has nothing to read, and stops no
// command: bubblewrap mounts only what is there, as Seatbelt does.
#[cfg(unix)]
#[tokio::test]
async fn a_command_runs_with_a_shared_folder_not_made_yet() {
    let scratch = Scratch::new("tools-unmade-shared");
    let mut place = worktree(&scratch);
    place.shared.push(scratch.join("tools"));
    let ran = call(
        &place,
        Network::Closed,
        "bash",
        json!({"command": "echo ran"}),
    )
    .await;
    assert_eq!((ran.error, ran.text.as_str()), (false, "ran\n"));
}

/// The size of `path`, which a command left running would grow.
fn size(path: &std::path::Path) -> u64 {
    fs::metadata(path).map_or(0, |meta| meta.len())
}

const TICKING: &str = "echo started; (while true; do echo x >> \
                       tick.txt; sleep 0.05; done) & sleep 30";

#[tokio::test]
async fn a_timeout_stops_the_command_and_all_it_started() {
    let scratch = Scratch::new("tools-timeout");
    let place = worktree(&scratch);
    let tick = place.worktree.join("tick.txt");

    // A loaded Windows machine can take longer than a short timeout
    // to start bash, which leaves nothing to stop, so a longer one
    // follows.
    for timeout in [3, 15, 25] {
        let began = Instant::now();
        let stopped = call(
            &place,
            Network::Closed,
            "bash",
            json!({"command": TICKING, "timeout": timeout}),
        )
        .await;

        assert!(began.elapsed() < Duration::from_secs(timeout + 7));
        assert!(stopped.error);
        assert_eq!(stopped.details.unwrap()["exitCode"], json!(-1));
        let before = size(&tick);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(size(&tick), before);
        if before > 0 || stopped.text.starts_with("started") {
            assert_eq!(
                stopped.text,
                format!("started\n\n[timed out after {timeout}s]")
            );
        }
        if before > 0 {
            return;
        }
    }
    panic!("bash did not start the loop within 25 seconds");
}

#[tokio::test]
async fn a_dropped_call_stops_the_command_and_all_it_started() {
    let scratch = Scratch::new("tools-dropped");
    let place = worktree(&scratch);
    let running = tokio::spawn({
        let place = place.clone();
        async move {
            call(
                &place,
                Network::Closed,
                "bash",
                json!({"command": TICKING}),
            )
            .await
        }
    });
    let tick = place.worktree.join("tick.txt");
    if tokio::time::timeout(Duration::from_secs(10), async {
        while size(&tick) == 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .is_err()
    {
        running.abort();
        panic!(
            "the command did not write tick.txt: {:?}",
            running.await
        );
    }

    running.abort();
    let _ = running.await;

    tokio::time::sleep(Duration::from_millis(200)).await;
    let before = size(&tick);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(size(&tick), before);
}

#[tokio::test]
async fn keeps_a_credential_out_of_kept_and_spilled_output_even_split_across_chunks()
 {
    let scratch = Scratch::new("tools-spill");
    let place = worktree(&scratch);
    let command = "seq 1 3000; printf 'key sk-test-'; sleep 0.2; \
                   printf 'secret-42\\n'";

    let ran = call(
        &place,
        Network::Closed,
        "bash",
        json!({"command": command}),
    )
    .await;

    assert!(!ran.error);
    assert!(ran.text.starts_with("1002\n"));
    assert!(ran.text.ends_with("3000\nkey [REDACTED]\n"));
    let spilled = ran.diagnostics[0]
        .message
        .strip_prefix("Full output: ")
        .unwrap()
        .to_owned();
    let full = fs::read_to_string(&spilled).unwrap();
    assert!(full.starts_with("1\n2\n3\n"));
    assert!(full.ends_with("3000\nkey [REDACTED]\n"));
    let read = call(
        &place,
        Network::Closed,
        "read",
        json!({"path": spilled, "offset": 3000}),
    )
    .await;
    assert_eq!(read.text, "3000\nkey [REDACTED]\n");
}

#[tokio::test]
async fn reads_a_long_file_in_parts_saying_where_to_go_on() {
    let scratch = Scratch::new("tools-read");
    let place = worktree(&scratch);
    let lines = (1..=2500).map(|n| n.to_string()).collect::<Vec<_>>();
    fs::write(place.worktree.join("long.txt"), lines.join("\n"))
        .unwrap();
    let read =
        |args: Value| call(&place, Network::Closed, "read", args);

    let head = read(json!({"path": "long.txt"})).await;
    let some =
        read(json!({"path": "long.txt", "offset": 10, "limit": 2}))
            .await;
    let past =
        read(json!({"path": "long.txt", "offset": 2600})).await;

    assert!(head.text.ends_with("\n2000"));
    assert_eq!(
        head.diagnostics[0].message,
        "Showing lines 1-2000 of 2500. Use offset=2001 to continue."
    );
    assert_eq!(some.text, "10\n11");
    assert_eq!(
        some.diagnostics[0].message,
        "2489 more lines in file. Use offset=12 to continue."
    );
    assert!(past.error);
    assert_eq!(
        past.diagnostics[0].message,
        "Offset 2600 is beyond end of file (2500 lines total)"
    );
}

#[tokio::test]
async fn writes_and_edits_nothing_out_of_reach() {
    let scratch = Scratch::new("tools-reach");
    let place = worktree(&scratch);
    let elsewhere = scratch.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(scratch.join("worktrees/home/1")).unwrap();
    symlink(&elsewhere, place.worktree.join("out")).unwrap();
    let write = |path: String| {
        call(
            &place,
            Network::Closed,
            "write",
            json!({"path": path, "content": "x"}),
        )
    };

    let up = write("../1/NOTES.md".into()).await;
    let full = write(format!("{}/x", text(&elsewhere))).await;
    let linked = write("out/sub/x".into()).await;

    for rejected in [&up, &full, &linked] {
        assert!(rejected.error);
    }
    assert_eq!(
        full.diagnostics[0].message,
        format!(
            "{}/x is out of this agent's reach to read",
            text(&elsewhere)
        )
    );
    assert!(!scratch.join("worktrees/home/1/NOTES.md").exists());
    assert!(!elsewhere.join("x").exists());
    assert!(!elsewhere.join("sub").exists());

    let notes = place.worktree.join("NOTES.md");
    fs::write(&notes, "# Notes\n").unwrap();
    let edit =
        |args: Value| call(&place, Network::Closed, "edit", args);
    let edited = edit(json!({
        "path": "NOTES.md",
        "edits": [{"oldText": "# Notes", "newText": "# Notes\nTea."}],
    }))
    .await;
    fs::write(place.worktree.join("raw.txt"), [0x61, 0xff, 0x0a])
        .unwrap();
    let raw = edit(json!({
        "path": "raw.txt",
        "edits": [{"oldText": "a", "newText": "A"}],
    }))
    .await;

    assert_eq!(
        edited.text,
        format!(
            "Successfully replaced 1 block(s) in {}.",
            text(&notes)
        )
    );
    assert_eq!(
        fs::read_to_string(&notes).unwrap(),
        "# Notes\nTea.\n"
    );
    assert_eq!(
        raw.diagnostics[0].message,
        format!(
            "Could not edit file: {}. Error code: invalid.",
            text(&place.worktree.join("raw.txt"))
        )
    );
    assert_eq!(
        fs::read(place.worktree.join("raw.txt")).unwrap(),
        [0x61, 0xff, 0x0a]
    );
}
