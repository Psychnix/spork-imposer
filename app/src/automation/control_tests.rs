// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

fn places() -> Places {
    Places {
        hotfolderd: PathBuf::from(r"C:\Program Files\Spork Imposer\spork-hotfolderd.exe"),
        launch_agent: PathBuf::from(
            "/Users/ana/Library/LaunchAgents/spork-imposer.hotfolderd.plist",
        ),
        uid: Some("501".to_owned()),
    }
}

const NONE: Installed = Installed {
    user: false,
    user_running: false,
    system: false,
};
/// The user service is installed but does not run.
const USER: Installed = Installed {
    user: true,
    user_running: false,
    system: false,
};
const USER_RUNNING: Installed = Installed {
    user: true,
    user_running: true,
    system: false,
};
const SYSTEM: Installed = Installed {
    user: false,
    user_running: false,
    system: true,
};

fn run(steps: &[(&str, &[&str])]) -> Plan {
    Plan::Run(
        steps
            .iter()
            .map(|(program, args)| Step::new(*program, args))
            .collect(),
    )
}

#[test]
fn linux_starts_and_stops_the_user_unit_and_hints_at_the_system_unit() {
    let p = places();
    assert_eq!(
        plan(Os::Linux, Op::Start, None, USER, &p),
        run(&[("systemctl", &["--user", "start", "spork-hotfolderd"])])
    );
    assert_eq!(
        plan(Os::Linux, Op::Stop, Some(Mode::User), USER_RUNNING, &p),
        run(&[("systemctl", &["--user", "stop", "spork-hotfolderd"])])
    );
    assert_eq!(
        plan(Os::Linux, Op::Stop, Some(Mode::User), USER, &p),
        Plan::Foreground,
        "the unit does not run: the connected runtime runs in a terminal"
    );
    assert_eq!(
        plan(Os::Linux, Op::Start, None, SYSTEM, &p),
        Plan::Hint("sudo systemctl start spork-hotfolderd".to_owned())
    );
    assert_eq!(
        plan(Os::Linux, Op::Stop, Some(Mode::Service), USER, &p),
        Plan::Hint("sudo systemctl stop spork-hotfolderd".to_owned()),
        "connected to the system service: only root stops it"
    );
    assert_eq!(plan(Os::Linux, Op::Start, None, NONE, &p), Plan::OfferInApp);
    assert_eq!(
        plan(Os::Linux, Op::Stop, Some(Mode::User), NONE, &p),
        Plan::Foreground,
        "a user service without a unit runs in a terminal"
    );
}

#[test]
fn macos_loads_and_kicks_the_launch_agent_and_hints_at_the_daemon() {
    let p = places();
    let Plan::Run(steps) = plan(Os::Mac, Op::Start, None, USER, &p) else {
        panic!("steps expected");
    };
    assert_eq!(steps.len(), 2);
    assert_eq!(
        steps[0].args,
        [
            "bootstrap",
            "gui/501",
            "/Users/ana/Library/LaunchAgents/spork-imposer.hotfolderd.plist"
        ]
    );
    assert!(steps[0].may_fail, "an agent that is loaded already is fine");
    assert_eq!(
        steps[1].args,
        ["kickstart", "gui/501/spork-imposer.hotfolderd"]
    );
    assert!(!steps[1].may_fail);
    assert_eq!(
        plan(Os::Mac, Op::Stop, Some(Mode::User), USER_RUNNING, &p),
        run(&[(
            "launchctl",
            &["bootout", "gui/501/spork-imposer.hotfolderd"]
        )])
    );
    assert_eq!(
        plan(Os::Mac, Op::Stop, Some(Mode::User), USER, &p),
        Plan::Foreground,
        "the agent does not run: the connected runtime runs in a terminal"
    );
    assert_eq!(
        plan(Os::Mac, Op::Start, None, SYSTEM, &p),
        Plan::Hint("sudo launchctl kickstart system/spork-imposer.hotfolderd".to_owned())
    );
    assert_eq!(
        plan(Os::Mac, Op::Stop, Some(Mode::Service), NONE, &p),
        Plan::Hint("sudo launchctl bootout system/spork-imposer.hotfolderd".to_owned())
    );
    assert_eq!(plan(Os::Mac, Op::Start, None, NONE, &p), Plan::OfferInApp);

    let without_uid = Places { uid: None, ..p };
    assert!(matches!(
        plan(Os::Mac, Op::Start, None, USER, &without_uid),
        Plan::Hint(command) if command.starts_with("launchctl bootstrap gui/$(id -u) ")
    ));
}

#[test]
fn windows_asks_for_administrator_rights_through_the_service_program() {
    let p = places();
    let Plan::Run(steps) = plan(Os::Windows, Op::Start, None, SYSTEM, &p) else {
        panic!("steps expected");
    };
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].program, PathBuf::from("powershell.exe"));
    let script = steps[0].args.last().unwrap();
    assert!(script.contains(r"-FilePath 'C:\Program Files\Spork Imposer\spork-hotfolderd.exe'"));
    assert!(script.contains("-ArgumentList 'service','start'"));
    assert!(script.contains("-Verb RunAs"));
    assert!(script.ends_with("exit $p.ExitCode"));

    let Plan::Run(steps) = plan(Os::Windows, Op::Stop, Some(Mode::Service), SYSTEM, &p) else {
        panic!("steps expected");
    };
    assert!(steps[0].args.last().unwrap().contains("'service','stop'"));
    assert_eq!(
        plan(Os::Windows, Op::Start, None, NONE, &p),
        Plan::OfferInApp
    );
    assert_eq!(
        plan(Os::Windows, Op::Stop, Some(Mode::User), SYSTEM, &p),
        Plan::Foreground
    );
}

#[test]
fn quotes_in_the_program_path_cannot_end_the_powershell_string() {
    let step = elevated(Path::new(r"C:\O'Brien\spork-hotfolderd.exe"), "start");
    assert!(step.args[3].contains(r"'C:\O''Brien\spork-hotfolderd.exe'"));
}

#[cfg(unix)]
#[test]
fn the_steps_stop_at_the_first_failure_unless_it_may_fail() {
    let ok = Step::new("true", &[]);
    let mut tolerated = Step::new("false", &[]);
    tolerated.may_fail = true;
    assert_eq!(super::run(&[tolerated, ok.clone()]), Ok(()));

    let failing = Step::new(
        "sh",
        &["-c", "echo first >&2; echo 'unit not found' >&2; exit 5"],
    );
    assert_eq!(super::run(&[failing, ok]), Err("unit not found".to_owned()));
    assert_eq!(
        super::run(&[Step::new("sh", &["-c", "exit 4"])]),
        Err("exit code 4".to_owned())
    );
    assert!(
        super::run(&[Step::new("/nonexistent/spork-test-program", &[])])
            .unwrap_err()
            .starts_with("/nonexistent/spork-test-program: ")
    );
}

#[test]
fn launchd_says_whether_the_agent_runs() {
    let running = "gui/501/spork-imposer.hotfolderd = {\n\tactive count = 1\n\tstate = running\n\tpid = 812\n}\n";
    let waiting =
        "gui/501/spork-imposer.hotfolderd = {\n\tactive count = 0\n\tstate = not running\n}\n";
    assert!(launchd_running(running));
    assert!(!launchd_running(waiting));
}
