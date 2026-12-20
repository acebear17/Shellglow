// SPDX-License-Identifier: GPL-3.0-only
//! Profiles against the rules (ADR 0021 R12): every profile with every mode, every kind of earlier yes and
//! every limit an organisation can set. A profile only ever asks more; it never gives what the rules don't.

use super::*;
use std::collections::BTreeSet;
use std::time::Duration;

const NOW: i64 = 1_800_000_000;
const MODES: [Mode; 5] = [Mode::Off, Mode::Read, Mode::Ask, Mode::AskOnce, Mode::Allow];
/// No profile chosen (as it was before profiles), then the three.
const PROFILES: [Option<Autonomy>; 4] =
    [None, Some(Autonomy::Assisted), Some(Autonomy::Semi), Some(Autonomy::Full)];

fn host(id: &str, groups: &[&str]) -> HostScope {
    HostScope {
        id: id.into(),
        address: format!("{id}.example.org"),
        groups: groups.iter().map(|g| (*g).into()).collect(),
    }
}
fn web() -> HostScope {
    host("web", &["prod"])
}
fn dev() -> HostScope {
    host("dev", &["lab"])
}
fn grant(scope: Scope, mode: Mode) -> Grant {
    Grant { scope, mode, tools: Tool::ALL.into_iter().collect(), ..Grant::default() }
}
fn rules(grants: Vec<Grant>, profile: Option<Autonomy>) -> PermissionSet {
    let mut p = PermissionSet::with_grants(grants);
    p.enable(NOW);
    p.autonomy = profile;
    p
}
/// A plain call of this tool from this program on this host: a harmless command or a harmless path.
fn call(tool: Tool, host: &HostScope, program: Option<&str>) -> Request {
    let mut r = Request::new(tool, Some(host.clone()), NOW);
    r.shell = Shell::Posix;
    r.program = program.map(str::to_string);
    if matches!(tool, Tool::RunCommand | Tool::RunSnippet | Tool::SendInput) {
        r.command = Some("uptime".into());
    }
    if matches!(
        tool,
        Tool::ListFiles
            | Tool::ReadFile
            | Tool::WriteFile
            | Tool::UploadFile
            | Tool::DownloadFile
            | Tool::DeleteFile
    ) {
        r.path = Some("/srv/app/x".into());
    }
    r
}
fn run(host: &HostScope) -> Request {
    call(Tool::RunCommand, host, Some("claude"))
}
/// 0 goes ahead, 1 asks, 2 is refused.
fn rank(d: &Decision) -> u8 {
    match d {
        Decision::Allow => 0,
        Decision::Ask(_) => 1,
        Decision::Deny(_) => 2,
    }
}
fn always(r: &Request) -> Standing {
    Standing::for_request(r, "always".into()).unwrap()
}
fn raised(program: Option<&str>, host: &str, level: Autonomy, minutes: i64) -> Elevation {
    Elevation {
        id: format!("raise-{host}"),
        program: program.map(str::to_string),
        host: host.into(),
        level,
        made_at: NOW,
        until: NOW + minutes * 60,
        named: None,
    }
}

#[test]
fn each_profile_with_each_mode_asks_exactly_as_often_as_it_says() {
    // (profile, mode) -> what a change comes to: plainly, after a yes for the session, with "Always allow".
    // A: goes ahead, Q: a person is asked, N: refused.
    let table: [(Option<Autonomy>, [&str; 5]); 4] = [
        //                          Off    Read   Ask    AskOnce Allow
        (None, ["NNN", "NNN", "QQA", "QAA", "AAA"]),
        (Some(Autonomy::Assisted), ["NNN", "NNN", "QQQ", "QQQ", "QQQ"]),
        (Some(Autonomy::Semi), ["NNN", "NNN", "QQA", "QAA", "QAA"]),
        (Some(Autonomy::Full), ["NNN", "NNN", "QQA", "QAA", "AAA"]),
    ];
    for (profile, row) in table {
        for (mode, want) in MODES.into_iter().zip(row) {
            let r = run(&web());
            let plain = rules(vec![grant(Scope::All, mode)], profile);
            let mut once = plain.clone();
            once.remember_once(&r);
            let mut standing = plain.clone();
            standing.standing.push(always(&r));
            let got: String = [&plain, &once, &standing]
                .into_iter()
                .map(|p| ["A", "Q", "N"][usize::from(rank(&p.decide(&r)))])
                .collect();
            assert_eq!(got, want, "{profile:?} with {mode:?}");
            // Looking is never asked about by a profile: it is allowed wherever the rule shares it at all.
            let look = call(Tool::ReadTerminal, &web(), Some("claude"));
            assert_eq!(
                rank(&plain.decide(&look)),
                if mode >= Mode::Read { 0 } else { 2 },
                "{profile:?} {mode:?}"
            );
        }
    }
}

#[test]
fn a_profile_says_why_it_asks_in_its_own_words() {
    let assisted = rules(vec![grant(Scope::All, Mode::Allow)], Some(Autonomy::Assisted));
    assert_eq!(
        assisted.decide(&run(&web())),
        Decision::Ask("under Assisted, every change is asked about".into())
    );
    let semi = rules(vec![grant(Scope::All, Mode::Allow)], Some(Autonomy::Semi));
    assert_eq!(
        semi.decide(&run(&web())),
        Decision::Ask("under Semi-autonomous, a change is asked about once in each session".into())
    );
    // Where the rule itself asks, the rule's words stay.
    let by_rule = rules(vec![grant(Scope::All, Mode::Ask)], Some(Autonomy::Semi));
    assert_eq!(by_rule.decide(&run(&web())), Decision::Ask("every change is asked about".into()));
}

/// Everything an organisation can take away, one thing at a time, and nothing.
fn policies() -> Vec<(&'static str, AccessPolicy)> {
    let only = |tools: &[Tool]| Some(tools.iter().copied().collect::<BTreeSet<_>>());
    vec![
        ("nothing", AccessPolicy::default()),
        ("off", AccessPolicy { enabled: Some(false), ..AccessPolicy::default() }),
        ("at most asking", AccessPolicy { max_mode: Some(Mode::Ask), ..AccessPolicy::default() }),
        ("at most looking", AccessPolicy { max_mode: Some(Mode::Read), ..AccessPolicy::default() }),
        ("at most once", AccessPolicy { max_mode: Some(Mode::AskOnce), ..AccessPolicy::default() }),
        (
            "two tools",
            AccessPolicy {
                allowed_tools: only(&[Tool::ListHosts, Tool::RunCommand]),
                ..AccessPolicy::default()
            },
        ),
        (
            "only looking tiers",
            AccessPolicy {
                allowed_tiers: Some([Tier::Read].into_iter().collect()),
                ..AccessPolicy::default()
            },
        ),
        (
            "another host only",
            AccessPolicy {
                allowed_hosts: Some(["dev".to_string()].into_iter().collect()),
                ..AccessPolicy::default()
            },
        ),
        (
            "another program only",
            AccessPolicy {
                allowed_programs: Some(["codex".to_string()].into_iter().collect()),
                ..AccessPolicy::default()
            },
        ),
        (
            "a refused command",
            AccessPolicy { denied_commands: vec!["uptime".into()], ..AccessPolicy::default() },
        ),
        (
            "at most assisted",
            AccessPolicy { max_autonomy: Some(Autonomy::Assisted), ..AccessPolicy::default() },
        ),
        ("at most semi", AccessPolicy { max_autonomy: Some(Autonomy::Semi), ..AccessPolicy::default() }),
    ]
}

/// Rules of every shape a person can write: for everything, a group, a host, one program; expired; with
/// refusals and allow lists; two that disagree.
fn rule_sets(mode: Mode) -> Vec<(&'static str, Vec<Grant>)> {
    let g = |scope| grant(scope, mode);
    vec![
        ("everything", vec![g(Scope::All)]),
        ("the host", vec![g(Scope::Host("web".into()))]),
        ("its group", vec![g(Scope::Group("prod".into()))]),
        ("another host", vec![g(Scope::Host("dev".into()))]),
        ("another group", vec![g(Scope::Group("lab".into()))]),
        ("this program", vec![Grant { programs: vec!["claude".into()], ..g(Scope::All) }]),
        ("another program", vec![Grant { programs: vec!["codex".into()], ..g(Scope::All) }]),
        ("over", vec![Grant { expires_at: Some(NOW - 1), ..g(Scope::All) }]),
        ("not over yet", vec![Grant { expires_at: Some(NOW + 60), ..g(Scope::All) }]),
        ("a refused command", vec![Grant { command_deny: vec!["uptime".into()], ..g(Scope::All) }]),
        ("other commands only", vec![Grant { command_allow: vec!["ls( .*)?".into()], ..g(Scope::All) }]),
        ("this command only", vec![Grant { command_allow: vec!["uptime".into()], ..g(Scope::All) }]),
        ("a refused folder", vec![Grant { path_deny: vec!["/srv/app".into()], ..g(Scope::All) }]),
        ("another folder only", vec![Grant { path_allow: vec!["/var/www".into()], ..g(Scope::All) }]),
        (
            "few tools",
            vec![Grant {
                tools: [Tool::ListHosts, Tool::ReadTerminal].into_iter().collect(),
                ..g(Scope::All)
            }],
        ),
        ("off on the host", vec![g(Scope::All), grant(Scope::Host("web".into()), Mode::Off)]),
        ("looking on the host", vec![g(Scope::All), grant(Scope::Host("web".into()), Mode::Read)]),
        ("more on the host", vec![grant(Scope::All, Mode::Read), g(Scope::Host("web".into()))]),
    ]
}

#[test]
fn no_profile_ever_gives_more_than_the_rules_did_without_one() {
    let mut looked_at = 0_u32;
    for mode in MODES {
        for (rules_name, grants) in rule_sets(mode) {
            for (policy_name, policy) in policies() {
                for tool in Tool::ALL {
                    let r = call(tool, &web(), Some("claude"));
                    // Without an earlier yes, with one for the session, with one for good.
                    for yes in 0..3 {
                        let build = |profile: Option<Autonomy>| {
                            let mut p = rules(grants.clone(), profile);
                            p.tighten(&policy);
                            if yes == 1 {
                                p.remember_once(&r);
                            }
                            if yes == 2
                                && let Some(s) = Standing::for_request(&r, "always".into())
                            {
                                p.standing.push(s);
                            }
                            p
                        };
                        let before = build(None).decide(&r);
                        for profile in Autonomy::ALL {
                            let now = build(Some(profile)).decide(&r);
                            let at = format!(
                                "{tool:?} under {profile:?}, rules {rules_name} ({mode:?}), policy {policy_name}, yes {yes}"
                            );
                            assert!(rank(&now) >= rank(&before), "{at}: {before:?} became {now:?}");
                            // What was refused stays refused for the same reason: a profile changes no refusal.
                            if rank(&before) == 2 {
                                assert_eq!(now, before, "{at}");
                            }
                            // Looking is the same under every profile.
                            if tool.only_reads() {
                                assert_eq!(now, before, "{at}");
                            }
                            looked_at += 1;
                        }
                        // Fully autonomous is the rules as written, unless the organisation holds it lower.
                        if policy.max_autonomy.is_none() {
                            assert_eq!(
                                build(Some(Autonomy::Full)).decide(&r),
                                before,
                                "{rules_name} {policy_name}"
                            );
                        }
                        // A stricter profile never asks less than a looser one.
                        let ranks: Vec<u8> =
                            Autonomy::ALL.into_iter().map(|a| rank(&build(Some(a)).decide(&r))).collect();
                        assert!(
                            ranks.is_sorted_by(|a, b| a >= b),
                            "{tool:?} {rules_name} {policy_name}: {ranks:?}"
                        );
                    }
                }
            }
        }
    }
    assert!(looked_at > 50_000, "the matrix shrank: {looked_at}");
}

#[test]
fn what_is_shown_before_a_choice_is_what_a_plain_call_gets() {
    for mode in MODES {
        for (rules_name, grants) in rule_sets(mode) {
            // Rules about single commands and folders are about a call, not a tool: the outlook leaves them out
            // and may only ever promise less than it keeps... never more (checked below).
            for (policy_name, policy) in policies() {
                for profile in PROFILES {
                    let mut p = rules(grants.clone(), profile);
                    p.tighten(&policy);
                    for tool in Tool::ALL {
                        let r = call(tool, &web(), Some("claude"));
                        let outlook = p.outlook(tool, Some(&web()), Some("claude"), NOW);
                        let decided = rank(&p.decide(&r));
                        let promised = match outlook {
                            Outlook::Alone => 0,
                            Outlook::Asks | Outlook::AsksOnce => 1,
                            Outlook::Refused => 2,
                        };
                        let at = format!("{tool:?} {profile:?} {rules_name} ({mode:?}) {policy_name}");
                        // Nothing is allowed where the outlook says it isn't.
                        assert!(decided >= promised, "{at}: shown {outlook:?}, decided {decided}");
                        // And for rules that say nothing about single commands or folders, they agree exactly.
                        let plain = !matches!(
                            rules_name,
                            "a refused command"
                                | "other commands only"
                                | "a refused folder"
                                | "another folder only"
                        ) && policy_name != "a refused command";
                        if plain {
                            assert_eq!(decided, promised, "{at}: shown {outlook:?}");
                        }
                    }
                    // The preview is the outlook of every tool, each in exactly one list.
                    let v = p.preview(Some(&web()), Some("claude"), NOW);
                    let listed = v.alone.len() + v.asks_once.len() + v.asks.len() + v.refused.len();
                    assert_eq!(listed, Tool::ALL.len());
                    assert_eq!(v.effective, p.effective(Some(&web()), Some("claude"), NOW));
                }
            }
        }
    }
}

#[test]
fn the_profile_that_counts_is_the_strictest_of_choice_rules_and_organisation() {
    let cap = |scope, level| Grant { autonomy: Some(level), ..grant(scope, Mode::Allow) };
    let effective = |p: &PermissionSet, h: &HostScope, program| p.effective(Some(h), Some(program), NOW);

    // Development goes far, staging less, production asks: one rule each, on top of one choice.
    let mut p = rules(
        vec![
            grant(Scope::All, Mode::Allow),
            Grant { id: "staging".into(), ..cap(Scope::Group("stage".into()), Autonomy::Semi) },
            Grant { id: "prod".into(), ..cap(Scope::Group("prod".into()), Autonomy::Assisted) },
            Grant { id: "codex".into(), programs: vec!["codex".into()], ..cap(Scope::All, Autonomy::Semi) },
        ],
        Some(Autonomy::Full),
    );
    let e = effective(&p, &dev(), "claude");
    assert_eq!(
        (e.level, e.source.clone(), e.chosen),
        (Some(Autonomy::Full), Source::Chosen, Some(Autonomy::Full))
    );
    let e = effective(&p, &host("stage-1", &["stage"]), "claude");
    assert_eq!((e.level, e.source), (Some(Autonomy::Semi), Source::Rule("staging".into())));
    let e = effective(&p, &web(), "claude");
    assert_eq!((e.level, e.source), (Some(Autonomy::Assisted), Source::Rule("prod".into())));
    // One program held lower everywhere; on production the stricter rule still wins.
    assert_eq!(effective(&p, &dev(), "codex").level, Some(Autonomy::Semi));
    assert_eq!(effective(&p, &dev(), "codex").source, Source::Rule("codex".into()));
    assert_eq!(effective(&p, &web(), "codex").level, Some(Autonomy::Assisted));
    // And that is what a call meets.
    assert_eq!(rank(&p.decide(&run(&dev()))), 0);
    assert_eq!(rank(&p.decide(&run(&web()))), 1);
    assert_eq!(rank(&p.decide(&call(Tool::RunCommand, &dev(), Some("codex")))), 1);

    // A rule never lifts the choice: it can only hold it lower.
    p.autonomy = Some(Autonomy::Assisted);
    p.grants = vec![cap(Scope::Host("dev".into()), Autonomy::Full)];
    let e = effective(&p, &dev(), "claude");
    assert_eq!((e.level, e.source), (Some(Autonomy::Assisted), Source::Chosen));
    assert_eq!(rank(&p.decide(&run(&dev()))), 1);

    // The organisation's most is over everything, and a narrower rule stays stricter under it.
    let mut p = rules(
        vec![
            grant(Scope::All, Mode::Allow),
            Grant { id: "prod".into(), ..cap(Scope::Group("prod".into()), Autonomy::Assisted) },
        ],
        Some(Autonomy::Full),
    );
    p.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Semi), ..AccessPolicy::default() });
    assert_eq!(p.max_autonomy(), Some(Autonomy::Semi));
    let e = effective(&p, &dev(), "claude");
    assert_eq!(
        (e.level, e.source, e.chosen),
        (Some(Autonomy::Semi), Source::Organisation, Some(Autonomy::Full))
    );
    assert_eq!(effective(&p, &web(), "claude").source, Source::Rule("prod".into()));
    // Tightening again only goes down.
    p.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Full), ..AccessPolicy::default() });
    assert_eq!(p.max_autonomy(), Some(Autonomy::Semi));
    p.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Assisted), ..AccessPolicy::default() });
    assert_eq!(effective(&p, &dev(), "claude").level, Some(Autonomy::Assisted));

    // Never chosen: the rules count as before, until a rule or the organisation says otherwise.
    let mut p = rules(vec![grant(Scope::All, Mode::Allow)], None);
    let e = effective(&p, &web(), "claude");
    assert_eq!((e.level, e.source, e.chosen), (None, Source::AsBefore, None));
    assert_eq!(rank(&p.decide(&run(&web()))), 0);
    p.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Assisted), ..AccessPolicy::default() });
    let e = effective(&p, &web(), "claude");
    assert_eq!((e.level, e.source), (Some(Autonomy::Assisted), Source::Organisation));
    assert_eq!(rank(&p.decide(&run(&web()))), 1);
}

#[test]
fn a_raised_profile_is_narrow_short_and_gives_nothing_the_rules_do_not() {
    let mut p = rules(vec![grant(Scope::All, Mode::Allow)], Some(Autonomy::Assisted));
    assert_eq!(rank(&p.decide(&run(&web()))), 1);
    p.raise(raised(Some("claude"), "web", Autonomy::Full, 15)).unwrap();
    let e = p.effective(Some(&web()), Some("claude"), NOW);
    assert_eq!(
        (e.level, e.source, e.chosen),
        (Some(Autonomy::Full), Source::Raised("raise-web".into()), Some(Autonomy::Assisted))
    );
    assert_eq!(e.until, Some(NOW + 900));
    assert_eq!(rank(&p.decide(&run(&web()))), 0);
    // Only that program, only that host, and no host at all is never one.
    assert_eq!(rank(&p.decide(&call(Tool::RunCommand, &web(), Some("codex")))), 1);
    assert_eq!(rank(&p.decide(&call(Tool::RunCommand, &web(), None))), 1);
    assert_eq!(rank(&p.decide(&run(&dev()))), 1);
    assert_eq!(p.effective(None, Some("claude"), NOW).level, Some(Autonomy::Assisted));
    // Until its last second, and not one more. Nothing has to run for it to end.
    let mut late = run(&web());
    late.now = NOW + 899;
    assert_eq!(rank(&p.decide(&late)), 0);
    late.now = NOW + 900;
    assert_eq!(rank(&p.decide(&late)), 1);
    assert_eq!(p.effective(Some(&web()), Some("claude"), NOW + 900).source, Source::Chosen);
    // A clock set back before it was made opens nothing either.
    late.now = NOW - 1;
    assert_eq!(rank(&p.decide(&late)), 1);
    assert_eq!(p.ended_elevations(NOW + 899).len(), 0);
    assert_eq!(p.ended_elevations(NOW + 900).len(), 1);
    assert!(p.elevations.is_empty());

    // It gives nothing the rules don't: every mode comes to what it comes to under the raised profile itself.
    for mode in MODES {
        for level in Autonomy::ALL {
            let mut low = rules(vec![grant(Scope::All, mode)], Some(Autonomy::Assisted));
            low.raise(raised(Some("claude"), "web", level, 5)).unwrap();
            let as_chosen = rules(vec![grant(Scope::All, mode)], Some(level));
            for tool in Tool::ALL {
                let r = call(tool, &web(), Some("claude"));
                assert_eq!(low.decide(&r), as_chosen.decide(&r), "{tool:?} {mode:?} raised to {level:?}");
            }
        }
    }
    // Raising to less than the choice changes nothing: it is not a way to be held lower by accident.
    let mut p = rules(vec![grant(Scope::All, Mode::Allow)], Some(Autonomy::Full));
    p.raise(raised(Some("claude"), "web", Autonomy::Assisted, 5)).unwrap();
    assert_eq!(p.effective(Some(&web()), Some("claude"), NOW).source, Source::Chosen);
    // One at a time for a program on a host: the new one takes the old one's place.
    p.raise(raised(Some("claude"), "web", Autonomy::Semi, 5)).unwrap();
    p.raise(raised(Some("claude"), "dev", Autonomy::Semi, 5)).unwrap();
    assert_eq!(p.elevations.len(), 2);
    assert_eq!(p.lower("raise-web").map(|e| e.level), Some(Autonomy::Semi));
    assert!(p.lower("raise-web").is_none());
    // Where no profile was chosen there is nothing to raise.
    let mut p = rules(vec![grant(Scope::All, Mode::Ask)], None);
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Full, 5)).is_err());
    assert!(p.elevations.is_empty());
    assert_eq!(p.preview(Some(&web()), Some("claude"), NOW).elevation_minutes, None);
    assert_eq!(p.effective(Some(&web()), Some("claude"), NOW).source, Source::AsBefore);
    assert_eq!(rank(&p.decide(&run(&web()))), 1);
}

#[test]
fn an_organisation_limits_or_forbids_raising_a_profile() {
    let base = || rules(vec![grant(Scope::All, Mode::Allow)], Some(Autonomy::Assisted));
    // An hour at most, whoever asks.
    let mut p = base();
    assert_eq!(p.elevation_minutes(), Some(60));
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Full, 61)).is_err());
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Full, 60)).is_ok());
    // Never without a host, never for no time, never backwards.
    assert!(p.raise(raised(Some("claude"), "", Autonomy::Full, 5)).is_err());
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Full, 0)).is_err());
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Full, -5)).is_err());

    // Shorter when the organisation says so; the strictest of several layers counts.
    let mut p = base();
    p.tighten(&AccessPolicy { max_elevation_minutes: Some(30), ..AccessPolicy::default() });
    p.tighten(&AccessPolicy { max_elevation_minutes: Some(10), ..AccessPolicy::default() });
    p.tighten(&AccessPolicy { max_elevation_minutes: Some(45), ..AccessPolicy::default() });
    assert_eq!(p.elevation_minutes(), Some(10));
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Full, 11)).is_err());
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Full, 10)).is_ok());
    // A limit above an hour is still an hour.
    let mut p = base();
    p.tighten(&AccessPolicy { max_elevation_minutes: Some(600), ..AccessPolicy::default() });
    assert_eq!(p.elevation_minutes(), Some(60));

    // Never past the organisation's most, and what was raised before a stricter policy came is dropped.
    let mut p = base();
    p.raise(raised(Some("claude"), "web", Autonomy::Full, 5)).unwrap();
    p.raise(raised(Some("claude"), "dev", Autonomy::Semi, 5)).unwrap();
    p.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Semi), ..AccessPolicy::default() });
    assert_eq!(p.elevations.iter().map(|e| e.host.as_str()).collect::<Vec<_>>(), ["dev"]);
    assert!(matches!(
        p.raise(raised(Some("claude"), "web", Autonomy::Full, 5)),
        Err(crate::Error::Denied(_))
    ));
    assert!(p.raise(raised(Some("claude"), "web", Autonomy::Semi, 5)).is_ok());
    // Taking the rules over (a setting changed) keeps only what is still allowed.
    let kept = p.elevations.clone();
    let mut next = base();
    next.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Assisted), ..AccessPolicy::default() });
    next.keep_raised(kept.clone());
    assert!(next.elevations.is_empty());
    let mut next = base();
    next.keep_raised(kept);
    assert_eq!(next.elevations.len(), 2);
    // And for no longer than a profile may be raised now.
    let mut next = base();
    next.tighten(&AccessPolicy { max_elevation_minutes: Some(2), ..AccessPolicy::default() });
    next.keep_raised(p.elevations.clone());
    assert_eq!(next.elevations.len(), 2);
    assert!(next.elevations.iter().all(|e| e.until - e.made_at == 120), "{:?}", next.elevations);

    // Forbidden altogether.
    let mut p = base();
    p.raise(raised(Some("claude"), "web", Autonomy::Semi, 5)).unwrap();
    p.tighten(&AccessPolicy { elevation_allowed: Some(false), ..AccessPolicy::default() });
    assert!(p.elevations.is_empty());
    assert_eq!(p.elevation_minutes(), None);
    assert!(matches!(
        p.raise(raised(Some("claude"), "web", Autonomy::Semi, 5)),
        Err(crate::Error::Denied(_))
    ));
    assert_eq!(p.preview(Some(&web()), Some("claude"), NOW).elevation_minutes, None);
    // `true` from one layer never undoes `false` from another.
    p.tighten(&AccessPolicy { elevation_allowed: Some(true), ..AccessPolicy::default() });
    assert_eq!(p.elevation_minutes(), None);
}

#[test]
fn limits_places_and_sharing_take_the_stricter_of_person_and_organisation() {
    let mut p = rules(vec![grant(Scope::All, Mode::Allow)], Some(Autonomy::Full));
    assert_eq!(p.limits(), Limits::NONE, "no limit unless someone sets one");
    p.limits = Limits { per_window: Some(50), per_minute: Some(20), ..Limits::careful() };
    p.tighten(&AccessPolicy {
        limits: Limits { per_window: Some(10), per_minute: Some(60), hosts: Some(4), ..Limits::NONE },
        ..AccessPolicy::default()
    });
    let l = p.limits();
    assert_eq!((l.per_window, l.per_minute, l.hosts, l.failures), (Some(10), Some(20), Some(1), Some(3)));
    assert_eq!(l.window, Some(Duration::from_secs(900)));
    // A person who set none still gets the organisation's.
    p.limits = Limits::NONE;
    assert_eq!(p.limits().per_window, Some(10));
    assert_eq!(p.limits().failures, None);

    // Where programs work: the person's way, or the most visible one the organisation leaves.
    let places = |list: &[Handling]| AccessPolicy {
        allowed_places: Some(list.iter().copied().collect()),
        ..AccessPolicy::default()
    };
    let mut p = rules(vec![], Some(Autonomy::Assisted));
    p.handling = Handling::Background;
    assert_eq!(p.handling(), Some(Handling::Background));
    p.tighten(&places(&[Handling::Dedicated, Handling::Ask]));
    assert_eq!(p.handling(), Some(Handling::Dedicated));
    assert!(!p.place_allowed(Handling::Background));
    p.handling = Handling::Ask;
    assert_eq!(p.handling(), Some(Handling::Ask));
    // What a person said to remember counts only while it is still allowed, and "ask" is never remembered.
    assert!(p.remember_place(Some("claude"), "web", Handling::Background));
    assert!(p.remember_place(Some("claude"), "dev", Handling::Dedicated));
    assert!(!p.remember_place(Some("claude"), "web2", Handling::Ask));
    assert!(!p.remember_place(Some("claude"), "", Handling::Dedicated));
    assert_eq!(p.remembered(Some("claude"), "web"), None);
    assert_eq!(p.remembered(Some("claude"), "dev"), Some(Handling::Dedicated));
    assert_eq!(p.remembered(Some("codex"), "dev"), None);
    assert_eq!(p.remembered(None, "dev"), None);
    // Saying it again for the same program and host takes the place of what was said.
    assert!(p.remember_place(Some("claude"), "dev", Handling::Background));
    assert_eq!(p.places.iter().filter(|r| r.host == "dev").count(), 1);
    // Two layers that leave nothing in common leave no way at all.
    p.tighten(&places(&[Handling::Background]));
    assert_eq!(p.handling(), None);
    assert_eq!(p.preview(None, None, NOW).handling, None);

    // Sharing a terminal: both the person and the organisation must allow it.
    let mut p = rules(vec![], Some(Autonomy::Assisted));
    assert!(!p.may_share(), "off until the settings say otherwise");
    p.sharing = true;
    assert!(p.may_share() && !p.sharing_forbidden());
    p.tighten(&AccessPolicy { sharing_allowed: Some(false), ..AccessPolicy::default() });
    p.tighten(&AccessPolicy { sharing_allowed: Some(true), ..AccessPolicy::default() });
    assert!(!p.may_share() && p.sharing_forbidden());
    assert!(!p.preview(None, None, NOW).sharing);
}

#[test]
fn nothing_a_profile_needs_is_saved_with_the_rules() {
    // The choice, raised profiles, limits and places come from the settings or last only while Shellglow runs:
    // a saved rule set can't carry a raised profile or a looser limit into the next start.
    let mut p = rules(vec![grant(Scope::All, Mode::Allow)], Some(Autonomy::Full));
    p.raise(raised(Some("claude"), "web", Autonomy::Full, 5)).unwrap();
    p.limits = Limits::careful();
    p.handling = Handling::Ask;
    p.sharing = true;
    p.remember_place(Some("claude"), "web", Handling::Dedicated);
    p.tighten(&AccessPolicy { max_autonomy: Some(Autonomy::Semi), ..AccessPolicy::default() });
    let saved = serde_json::to_string(&p).unwrap();
    for word in ["autonomy\":\"full", "elevations", "limits", "handling", "places", "sharing", "raise-web"] {
        assert!(!saved.contains(word), "{word} was saved: {saved}");
    }
    let back: PermissionSet = serde_json::from_str(&saved).unwrap();
    assert_eq!(back.autonomy, None);
    assert!(back.elevations.is_empty() && back.places.is_empty() && !back.sharing);
    assert_eq!(back.limits, Limits::NONE);
    assert_eq!(back.max_autonomy(), None, "policy is applied anew on each start, never read back");
    // A rule's own cap is part of the rule and is kept; rules written before caps existed still read.
    let capped =
        Grant { autonomy: Some(Autonomy::Assisted), ..grant(Scope::Host("web".into()), Mode::Allow) };
    let text = serde_json::to_string(&capped).unwrap();
    assert!(text.contains("\"autonomy\":\"assisted\""));
    assert_eq!(serde_json::from_str::<Grant>(&text).unwrap().autonomy, Some(Autonomy::Assisted));
    let old = r#"{"id":"g1","scope":{"kind":"host","id":"web"},"tools":["run_command"],"mode":"allow"}"#;
    let g: Grant = serde_json::from_str(old).unwrap();
    assert_eq!((g.scope.clone(), g.mode, g.autonomy), (Scope::Host("web".into()), Mode::Allow, None));
    assert!(!serde_json::to_string(&g).unwrap().contains("autonomy"));
}
