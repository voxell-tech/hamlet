//! The shell tools, one per shell language. Each is pi's `bash` with
//! a `network` flag, a time limit a model may only shorten, and hints
//! where the sandbox refused a write (C16, C19). Every credential is
//! taken out of its output before any of it is kept (C32).

#[cfg(any(windows, test))]
mod find;

use std::io::{self, Write};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hamlet_os::fs::path;
use hamlet_protocol::runtime::{
    DiagnosticSeverity, ToolSpec, ToolSpecReplay, ToolSpecRetain,
};
use hamlet_sandbox::scrub::scrub_text;
use hamlet_sandbox::{ExecError, FileKind};
use hamlet_workspace_wire::Code;
use serde_json::{Map, Value, json};

use super::environment::Reach;
use super::truncate::{MAX_BYTES, MAX_LINES, Tail};
use super::{Arguments, Outcome, Place, diagnostic, number_words};
use crate::society::oversight::overview::{REASON, reason_schema};

/// Seconds a command may run, which a model can request to shorten
/// and never to lengthen: an hour, so a build of a large project
/// ends.
pub(crate) const WALL_SECS: u64 = 60 * 60;

/// Words a sandbox refuses a write with: Seatbelt's, then
/// bubblewrap's.
const REFUSED: [&str; 3] = [
    "Operation not permitted",
    "Read-only file system",
    "Permission denied",
];

/// Said after a command the sandbox stopped, while the hamlet works
/// on no folder.
const OUTSIDE: &str = "\n[The sandbox lets a command write only \
                       inside the workspace, which is its working \
                       directory. Use a relative path there, not \
                       /tmp or another folder.]";

/// Said after a command the sandbox stopped, while the hamlet works
/// on a folder.
const OUTSIDE_PROJECT: &str = "\n[The sandbox lets a command write \
                               only in the project folder and in \
                               your own workspace, and keeps \
                               Hamlet's own folder closed to it.]";

/// Run before a PowerShell script: UTF-8 both ways, as the server
/// reads output, and no progress records.
const PREAMBLE: &str = r"try { [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false) } catch {}
$OutputEncoding = [Text.UTF8Encoding]::new($false)
$ProgressPreference = 'SilentlyContinue'
";

/// Run after a PowerShell script, which on its own exits 1 for any
/// failure: the last native command's exit code, as bash reports.
const EPILOGUE: &str = r"
if ($?) { exit 0 }
if ($LASTEXITCODE) { exit $LASTEXITCODE }
exit 1
";

/// Characters a Windows command line holds, less room for quoting.
const COMMAND_LINE: usize = 32_000;

/// The language a shell tool takes its commands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    Bash,
    PowerShell,
}

impl Dialect {
    pub(crate) const ALL: [Self; 2] = [Self::Bash, Self::PowerShell];

    /// The name of the tool a model calls.
    pub(crate) fn tool(self) -> &'static str {
        match self {
            Self::Bash => "bash",
            Self::PowerShell => "powershell",
        }
    }

    pub(crate) fn of_tool(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dialect| dialect.tool() == name)
    }

    /// The language's name at the start of a sentence.
    fn title(self) -> &'static str {
        match self {
            Self::Bash => "Bash",
            Self::PowerShell => "PowerShell",
        }
    }

    /// Words that reach the network in this dialect, besides the
    /// ones every dialect shares, in lower case.
    pub(crate) fn network_words(self) -> &'static [&'static str] {
        match self {
            Self::Bash => &["rsync", "nc", "brew install"],
            Self::PowerShell => &[
                "invoke-webrequest",
                "iwr",
                "invoke-restmethod",
                "irm",
                "start-bitstransfer",
                "winget install",
                "install-module",
            ],
        }
    }

    /// The command a model is told to run to read line `line` of
    /// `path` from byte `from`, counted from one.
    pub(crate) fn line_hint(
        self,
        path: &str,
        line: f64,
        from: usize,
    ) -> String {
        match self {
            Self::Bash => format!(
                "Use bash: sed -n '{}p' {path} | tail -c +{from}",
                number_words(line)
            ),
            Self::PowerShell => format!(
                "Use PowerShell: $b = \
                 [Text.Encoding]::UTF8.GetBytes(@(Get-Content \
                 -Encoding UTF8 -LiteralPath '{path}')[{}]); \
                 [Text.Encoding]::UTF8.GetString($b, {skip}, \
                 $b.Length - {skip})",
                number_words(line - 1.0),
                skip = from - 1
            ),
        }
    }
}

/// A PowerShell a Windows machine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "only Windows offers PowerShell")
)]
pub(crate) enum Edition {
    /// `pwsh`, PowerShell 7.
    Seven,
    /// `powershell.exe`, Windows PowerShell 5.1.
    Windows,
}

impl Edition {
    /// The tool's description of it.
    fn description(self) -> &'static str {
        match self {
            Self::Seven => " It runs PowerShell 7 (pwsh).",
            Self::Windows => {
                " It runs Windows PowerShell 5.1, which has no `&&` \
                 or `||`: chain with `;` and test `$?`."
            }
        }
    }
}

/// A shell a workspace offers.
#[derive(Clone, Debug)]
pub(crate) struct Shell {
    dialect: Dialect,
    program: String,
    /// The PowerShell `program` is.
    edition: Option<Edition>,
}

impl Shell {
    pub(crate) fn spec(&self) -> ToolSpec {
        let tool = self.dialect.tool();
        let parameters = json!({
            "type": "object",
            "required": ["command"],
            "properties": {
                "command": {
                    "type": "string",
                    "description": format!(
                        "{} command to execute",
                        self.dialect.title()
                    ),
                },
                "timeout": {
                    "type": "number",
                    "description": format!(
                        "Timeout in seconds, at most {WALL_SECS}"
                    ),
                },
                "network": {
                    "type": "boolean",
                    "description":
                        "True when the command needs the network.",
                },
                (REASON): reason_schema(),
            },
        });
        ToolSpec {
            name: tool.into(),
            description: format!(
                "Execute a {tool} command in the current working \
                 directory. Returns combined stdout and stderr. \
                 Output is truncated to last {MAX_LINES} lines or \
                 {}KB (whichever is hit first). If truncated, full \
                 output is saved to a temp file. Optionally provide \
                 a timeout in seconds. It stops after {WALL_SECS} \
                 seconds, or sooner with `timeout`.{}",
                MAX_BYTES / 1024,
                self.edition.map_or("", Edition::description)
            ),
            parameters: match parameters {
                Value::Object(map) => map.into_iter().collect(),
                _ => Default::default(),
            },
            replay: ToolSpecReplay::Unsafe,
            retain: Some(ToolSpecRetain::Tail),
        }
    }

    /// The argv that starts this shell for a person to type into.
    #[cfg(windows)]
    fn interactive(&self) -> Vec<String> {
        let mut argv = vec![self.program.clone()];
        match self.dialect {
            Dialect::PowerShell => argv.push("-NoLogo".into()),
            Dialect::Bash => {
                argv.extend(["--login".into(), "-i".into()]);
            }
        }
        argv
    }

    /// The argv that runs `script`, and the file holding the script
    /// while it runs where the command line does not. That file is
    /// in `tmp`, the command's private temp folder.
    fn invocation(
        &self,
        script: &str,
        tmp: Option<&str>,
    ) -> io::Result<(Vec<String>, Option<ScriptFile>)> {
        if self.dialect == Dialect::Bash {
            let argv = vec![
                self.program.clone(),
                "-c".into(),
                script.into(),
            ];
            return Ok((argv, None));
        }
        let whole = format!("{PREAMBLE}{script}{EPILOGUE}");
        let mut argv = [
            self.program.as_str(),
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            // Without it, pwsh writes an encoded command's errors as
            // CLIXML once stderr is a pipe.
            "-OutputFormat",
            "Text",
        ]
        .map(String::from)
        .to_vec();
        // Windows PowerShell 5.1 writes them as CLIXML whatever
        // -OutputFormat says, so it always runs a file.
        if self.edition != Some(Edition::Windows) {
            let utf16 = whole
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            let encoded =
                ["-EncodedCommand".into(), STANDARD.encode(utf16)];
            let length = argv
                .iter()
                .chain(&encoded)
                .map(|word| word.len() + 3)
                .sum::<usize>();
            if length <= COMMAND_LINE {
                argv.extend(encoded);
                return Ok((argv, None));
            }
        }
        let tmp = tmp.ok_or_else(|| {
            io::Error::other("no temp folder holds the script")
        })?;
        let file = ScriptFile::write(tmp, &whole)?;
        argv.extend(["-File".into(), file.0.clone()]);
        Ok((argv, Some(file)))
    }
}

/// A script kept in a file while it runs, removed when dropped.
struct ScriptFile(String);

impl ScriptFile {
    fn write(tmp: &str, script: &str) -> io::Result<Self> {
        let kept = Self(path::join(&[
            tmp,
            &format!("hamlet-{}.ps1", uuid::Uuid::new_v4()),
        ]));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&kept.0)?;
        // Without the byte order mark, Windows PowerShell 5.1 reads
        // the file in the ANSI code page.
        file.write_all(b"\xEF\xBB\xBF")?;
        file.write_all(script.as_bytes())?;
        Ok(kept)
    }
}

impl Drop for ScriptFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The shells a workspace offers.
#[derive(bevy_ecs::resource::Resource, Clone, Debug)]
pub(crate) struct Shells(Vec<Shell>);

impl Shells {
    /// This machine's: bash, found on the sandbox's `PATH`.
    #[cfg(not(windows))]
    pub(crate) fn local() -> Self {
        Self(vec![Shell {
            dialect: Dialect::Bash,
            program: "bash".into(),
            edition: None,
        }])
    }

    /// This machine's: PowerShell, then Git Bash where it is
    /// installed. The first shell's line hint is the one a model is
    /// given, and PowerShell's quotes a Windows path.
    #[cfg(windows)]
    pub(crate) fn local() -> Self {
        let powershell = find::powershell(&find::Machine).map(
            |(program, edition)| Shell {
                dialect: Dialect::PowerShell,
                program,
                edition: Some(edition),
            },
        );
        let bash =
            find::git_bash(&find::Machine).map(|program| Shell {
                dialect: Dialect::Bash,
                program,
                edition: None,
            });
        Self(powershell.into_iter().chain(bash).collect())
    }

    /// The argv that starts the first shell offered for a person to
    /// type into: PowerShell, else Git Bash.
    #[cfg(windows)]
    pub(crate) fn interactive(&self) -> Option<Vec<String>> {
        self.0.first().map(Shell::interactive)
    }

    /// A remote workspace's: bash at its fixed path.
    pub(crate) fn remote() -> Self {
        Self(vec![Shell {
            dialect: Dialect::Bash,
            program: "/bin/bash".into(),
            edition: None,
        }])
    }

    pub(crate) fn specs(&self) -> impl Iterator<Item = ToolSpec> {
        self.0.iter().map(Shell::spec)
    }

    /// The offered shell whose tool is `name`.
    pub(super) fn named(&self, name: &str) -> Option<&Shell> {
        let dialect = Dialect::of_tool(name)?;
        self.0.iter().find(|shell| shell.dialect == dialect)
    }

    /// The dialect of the first shell offered.
    pub(super) fn dialect(&self) -> Option<Dialect> {
        self.0.first().map(|shell| shell.dialect)
    }
}

/// pi's `timeout` in seconds, at most [`WALL_SECS`]; none when it is
/// not a finite number above zero.
fn seconds(timeout: Option<f64>) -> Option<f64> {
    let wall =
        timeout.unwrap_or(WALL_SECS as f64).min(WALL_SECS as f64);
    (wall.is_finite() && wall > 0.0).then_some(wall)
}

pub(super) async fn run(
    shell: &Shell,
    env: &mut impl Reach,
    place: &Place,
    secrets: &[String],
    arguments: &Map<String, Value>,
    shown: Option<&crate::terminals::Feed>,
) -> Outcome {
    let args = Arguments::new(shell.dialect.tool(), arguments);
    let checked = (
        args.string("command"),
        args.number("timeout"),
        args.boolean("network"),
    );
    let (command, timeout) = match checked {
        (Ok(command), Ok(timeout), Ok(_)) => (command, timeout),
        (Err(invalid), ..)
        | (_, Err(invalid), _)
        | (.., Err(invalid)) => {
            return invalid;
        }
    };
    let cwd = env.cwd().to_owned();
    match env.file_info(&cwd).await {
        Ok(info) if info.kind == FileKind::Directory => {}
        Err(error) if error.code != Code::NotFound => {
            return Outcome::failed(error.message);
        }
        _ => {
            return Outcome::failed(format!(
                "Error: the folder {cwd} is gone. Tell the chief."
            ));
        }
    }
    let wall = seconds(timeout);
    let mut kept = Tail::default();
    let mut diagnostics = Vec::new();
    let mut exit_code = -1;
    let mut ended = false;
    let fail = |kept: &mut Tail, reason: &str| {
        kept.push(&scrub_text(
            secrets,
            &format!(
                "Error: {reason}. Inspect the output before trying \
                 again, or tell the chief."
            ),
        ));
    };
    let full_output =
        |spill: &Option<String>, diagnostics: &mut Vec<_>| {
            if let Some(path) = spill {
                diagnostics.push(diagnostic(
                    DiagnosticSeverity::Info,
                    "full_output",
                    format!("Full output: {path}"),
                ));
            }
        };
    if let Some(wall) = wall {
        let ran = match shell.invocation(command, env.tmp()) {
            Ok((argv, _script)) => {
                env.exec(
                    &argv,
                    Duration::from_secs_f64(wall),
                    secrets,
                    &mut |text| {
                        kept.push(text);
                        if let Some(shown) = shown {
                            shown.print_lines(text);
                        }
                    },
                )
                .await
            }
            Err(error) => Err(ExecError::Spawn(error.to_string())),
        };
        match ran {
            Ok(ran) => {
                full_output(&ran.spill, &mut diagnostics);
                exit_code = ran.exit_code;
                ended = true;
                if exit_code != 0 {
                    diagnostics.push(diagnostic(
                        DiagnosticSeverity::Error,
                        "exit_code",
                        format!(
                            "Command exited with code {exit_code}"
                        ),
                    ));
                }
            }
            Err(ExecError::Timeout { spill }) => {
                full_output(&spill, &mut diagnostics);
                kept.push(&format!(
                    "\n[timed out after {}s]",
                    number_words(wall)
                ));
            }
            Err(ExecError::Spawn(reason)) => fail(&mut kept, &reason),
            Err(ExecError::Spill(message)) => {
                return Outcome {
                    text: kept.text(),
                    ..Outcome::thrown("tool_error", message)
                };
            }
        }
    } else {
        fail(
            &mut kept,
            "Invalid timeout: must be a finite number of seconds",
        );
    }
    if ended
        && exit_code != 0
        && REFUSED.iter().any(|words| kept.text().contains(words))
    {
        kept.push(if place.folder.is_none() {
            OUTSIDE
        } else {
            OUTSIDE_PROJECT
        });
    }
    let details = json!({
        "exitCode": exit_code,
        "policy": env.policy(),
        "degraded": env.degraded(),
    });
    Outcome {
        text: kept.text(),
        error: exit_code != 0,
        details: details.as_object().cloned(),
        diagnostics,
        images: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    fn powershell(program: &str, edition: Edition) -> Shell {
        Shell {
            dialect: Dialect::PowerShell,
            program: program.into(),
            edition: Some(edition),
        }
    }

    #[test]
    fn a_script_past_the_limit_runs_from_a_ps1_file_in_the_private_temp_folder()
     {
        let tmp = hamlet_testing::Scratch::new("powershell-tmp");
        let tmp = path::text(&tmp);
        let shell = powershell("pwsh.exe", Edition::Seven);
        let (argv, file) = shell
            .invocation(&"y".repeat(10_000), Some(&tmp))
            .unwrap();
        assert!(file.is_none());
        assert_eq!(argv[argv.len() - 2], "-EncodedCommand");
        let windows = powershell("powershell.exe", Edition::Windows);
        let (argv, file) =
            windows.invocation("exit 3", Some(&tmp)).unwrap();
        assert_eq!(
            argv[argv.len() - 2..],
            ["-File", file.unwrap().0.as_str()]
        );
        let script = "é".repeat(20_000);
        let (argv, file) =
            shell.invocation(&script, Some(&tmp)).unwrap();
        let file = file.unwrap();
        assert_eq!(
            argv[argv.len() - 2..],
            ["-File", file.0.as_str()]
        );
        assert_eq!(path::dirname(&file.0), tmp);
        let written = fs::read(&file.0).unwrap();
        let written = String::from_utf8(written).unwrap();
        assert!(written.starts_with('\u{feff}'));
        assert!(written.contains(&script));
        let kept = file.0.clone();
        drop(file);
        assert!(!Path::new(&kept).exists());
    }

    /// Each PowerShell this machine has: Windows PowerShell 5.1, and
    /// pwsh where it is on `PATH`.
    #[cfg(windows)]
    fn powershells() -> Vec<Shell> {
        let root = std::env::var("SystemRoot").unwrap();
        let mut shells = vec![powershell(
            &format!(
                r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe"
            ),
            Edition::Windows,
        )];
        if let Some((program, Edition::Seven)) =
            find::powershell(&find::Machine)
        {
            shells.push(powershell(&program, Edition::Seven));
        }
        shells
    }

    /// Runs `command` with `shell` in a scratch worktree.
    #[cfg(windows)]
    async fn call(shell: &Shell, command: &str) -> Outcome {
        use hamlet_sandbox::{AllLeftovers, Sandbox};

        use crate::tools::builtin::{Network, ToolSession};

        let scratch = hamlet_testing::Scratch::new("shell-call");
        let worktree = scratch.join("worktrees/home/0");
        fs::create_dir_all(&worktree).unwrap();
        let place = Place {
            worktree,
            folder: None,
            also: Vec::new(),
            unconfined: false,
            realm: scratch.to_path_buf(),
            shared: Vec::new(),
        };
        let Value::Object(arguments) =
            json!({"command": command, "timeout": 60})
        else {
            unreachable!("the arguments are an object");
        };
        ToolSession::local(
            place,
            Network::Closed,
            Sandbox::testing(),
            Shells(vec![shell.clone()]),
            AllLeftovers::default().of(1),
        )
        .run(&[], shell.dialect.tool(), &arguments, None)
        .await
    }

    #[cfg(windows)]
    fn exit_code(outcome: &Outcome) -> i64 {
        outcome.details.as_ref().unwrap()["exitCode"]
            .as_i64()
            .unwrap()
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn powershell_keeps_exit_codes_and_utf8_on_both_editions() {
        for shell in powershells() {
            let ran = call(&shell, "exit 3").await;
            assert_eq!(exit_code(&ran), 3, "{shell:?} {ran:?}");
            let ran = call(&shell, "cmd /c exit 5").await;
            assert_eq!(exit_code(&ran), 5, "{shell:?} {ran:?}");
            let ran = call(&shell, "Get-Item missing").await;
            assert_ne!(exit_code(&ran), 0, "{shell:?} {ran:?}");
            assert!(
                !ran.text.contains("CLIXML"),
                "{shell:?} {ran:?}"
            );
            let ran = call(&shell, "Write-Output 'café'").await;
            assert_eq!(ran.text.trim(), "café", "{shell:?} {ran:?}");
            assert_eq!(exit_code(&ran), 0, "{shell:?} {ran:?}");
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn git_bash_runs_a_multi_line_script_with_quotes() {
        let bash = Shell {
            dialect: Dialect::Bash,
            program: find::git_bash(&find::Machine).unwrap(),
            edition: None,
        };
        let ran = call(
            &bash,
            "printf '%s\\n' \"a  b\" 'c\"d'\necho \"$((1 + 2))\"",
        )
        .await;
        assert_eq!(ran.text, "a  b\nc\"d\n3\n", "{ran:?}");
    }
}
