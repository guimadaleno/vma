use super::*;

const M: &str = "t1";
const A: &str = "100@1";
const B: &str = "200@2";
const C: &str = "300@3";

fn ask(name: &str) -> Ask {
    Ask {
        name: name.into(),
        purpose: None,
        minutes: MINUTES,
        wait: false,
        force: false,
    }
}

fn waiting(name: &str) -> Ask {
    Ask {
        wait: true,
        ..ask(name)
    }
}

fn process(id: u32, parent: u32, program: &str) -> Process {
    Process {
        id,
        parent,
        program: program.into(),
    }
}

/// A book where A took the turn as `a` at 1000 s.
fn held() -> Book {
    let mut book = Book::default();
    assert_eq!(book.take(M, A, "1@1", &ask("a"), s(1000)), Ok(Took::Taken));
    book
}

/// Seconds as the book counts them, in milliseconds.
fn s(seconds: u64) -> u64 {
    seconds * 1000
}

fn everyone(_: &str) -> bool {
    true
}

#[test]
fn a_session_is_the_nearest_ancestor_that_passes_nothing_along() {
    // A WSL terminal: its wsl.exe starts what its shells run.
    let list = [
        process(1, 0, "explorer.exe"),
        process(2, 1, "wsl.exe"),
        process(3, 2, "cmd.exe"),
        process(4, 3, "vma.exe"),
    ];
    assert_eq!(session(&list, 4, |id| Some(u64::from(id))), 2);
    // An agent on Windows, through a shell of its own for each command.
    let list = [
        process(10, 0, "claude.exe"),
        process(11, 10, "BASH.EXE"),
        process(12, 11, "timeout.exe"),
        process(13, 12, "vma.exe"),
    ];
    assert_eq!(session(&list, 13, |id| Some(u64::from(id))), 10);
}

#[test]
fn a_broken_chain_stands_for_itself_where_it_breaks() {
    // The shell's parent is gone.
    let list = [process(3, 9, "bash.exe"), process(4, 3, "vma.exe")];
    assert_eq!(session(&list, 4, |id| Some(u64::from(id))), 3);
    // Its number was taken by a process started later.
    let list = [
        process(2, 0, "wsl.exe"),
        process(3, 2, "bash.exe"),
        process(4, 3, "vma.exe"),
    ];
    let started = |id| Some(if id == 2 { 50 } else { u64::from(id) });
    assert_eq!(session(&list, 4, started), 3);
    // Nothing above it at all.
    assert_eq!(session(&[process(4, 0, "vma.exe")], 4, |_| Some(1)), 4);
    // Numbers reused into a loop.
    let list = [process(5, 6, "bash.exe"), process(6, 5, "sh.exe")];
    assert_eq!(session(&list, 5, |_| Some(1)), 5);
}

#[test]
fn a_key_is_a_process_and_its_start() {
    assert_eq!(key(18940, 1337), "18940@1337");
    assert_eq!(process_of("18940@1337"), Some((18940, 1337)));
    assert_eq!(process_of("18940"), None);
    assert_eq!(process_of("x@1"), None);
}

#[test]
fn the_book_reads_back_what_it_writes() {
    let mut book = held();
    book.turn.as_mut().unwrap().purpose = Some("testing #4".into());
    book.take(M, B, "2@2", &waiting("b"), s(1001)).unwrap();
    book.take(M, C, "3@3", &waiting("c"), s(1002)).unwrap();
    book.last = Some(Last {
        name: None,
        caller: C.into(),
        since: s(10),
        ended: s(20),
        how: End::Taken(Some("a".into())),
    });
    let values = book.values();
    let back = Book::read([&values[0], &values[1], &values[2]]);
    assert_eq!(back, book);
    assert_eq!(Book::read(["", "", ""]), Book::default());
    assert_eq!(
        Book::default().values(),
        [String::new(), String::new(), String::new()]
    );
}

#[test]
fn a_damaged_key_frees_rather_than_holds() {
    let book = Book::read(["{\"caller\":", "[{\"name\":1}]", "{\"how\":\"odd\"}"]);
    assert_eq!(book, Book::default());
}

#[test]
fn a_turn_unused_for_its_minutes_lapses() {
    let mut book = held();
    book.tidy(s(1000 + 599), &everyone);
    assert!(book.turn.is_some());
    book.tidy(s(1000 + 600), &everyone);
    assert_eq!(book.turn, None);
    let last = book.last.unwrap();
    assert_eq!(
        (last.how, last.ended, last.since),
        (End::Lapsed, s(1600), s(1000))
    );
}

#[test]
fn a_command_running_holds_the_turn_past_its_minutes() {
    let mut book = held();
    assert_eq!(book.act(M, A, s(1010), s(3600), false), Ok(Acted::Renewed));
    book.tidy(s(1010 + 3599), &everyone);
    assert!(book.turn.is_some());
    book.tidy(s(1010 + 3600), &everyone);
    assert_eq!(book.turn, None);
}

#[test]
fn a_long_command_holds_the_turn_only_while_it_runs() {
    let mut book = held();
    // Within the turn's minutes, nothing holds it longer.
    assert_eq!(book.act(M, A, s(1010), s(300), false), Ok(Acted::Same));
    assert_eq!(book.held_until(A, s(1010), s(300)), None);
    // Past them, the command holds it until its end, and lets go once done.
    assert_eq!(book.act(M, A, s(1010), s(3600), false), Ok(Acted::Renewed));
    assert_eq!(book.held_until(A, s(1010), s(3600)), Some(s(4610)));
    // Another command of the holder's that holds it longer keeps it held.
    assert_eq!(book.act(M, A, s(1020), s(7200), false), Ok(Acted::Renewed));
    assert!(!book.done(A, s(4610), s(1030)));
    assert!(!book.done(B, s(8220), s(1030)));
    assert!(book.done(A, s(8220), s(1040)));
    assert_eq!(book.turn.as_ref().unwrap().ends(), s(1640));
    // A command that takes a free turn holds it the same way.
    let mut book = Book::default();
    assert_eq!(book.act(M, A, s(1000), s(3600), false), Ok(Acted::Took));
    assert_eq!(book.held_until(A, s(1000), s(3600)), Some(s(4600)));
    let mut book = Book::default();
    assert_eq!(book.act(M, A, s(1000), s(60), false), Ok(Acted::Took));
    assert_eq!(book.turn.as_ref().unwrap().busy, 0);
}

#[test]
fn a_clock_set_back_renews_nothing_and_breaks_nothing() {
    let mut book = held();
    assert!(!book.look(A, s(990)));
    assert_eq!(book.act(M, A, s(990), 0, false), Ok(Acted::Same));
}

#[test]
fn a_turn_ends_with_its_session_and_a_place_with_its_waiter() {
    let mut book = held();
    book.take(M, B, "2@2", &waiting("b"), s(1001)).unwrap();
    book.take(M, C, "3@3", &waiting("c"), s(1002)).unwrap();
    book.tidy(s(1003), &|k: &str| k != A && k != "2@2");
    assert_eq!(book.turn, None);
    assert_eq!(book.last.as_ref().unwrap().how, End::Gone);
    assert_eq!(book.last.as_ref().unwrap().ended, s(1003));
    let line: Vec<&str> = book.line.iter().map(|w| w.caller.as_str()).collect();
    assert_eq!(line, [C]);
}

#[test]
fn a_command_takes_a_free_turn_and_is_refused_anothers() {
    let mut book = Book::default();
    assert_eq!(book.act(M, A, s(1000), s(0), false), Ok(Acted::Took));
    let t = book.turn.clone().unwrap();
    assert_eq!((t.name, t.caller.as_str(), t.minutes), (None, A, MINUTES));
    let refused = book.act(M, B, s(1065), s(0), false).unwrap_err();
    assert_eq!(
        refused,
        "t1 is taken by a session that gave no name, for 1 min now; it is free once given \
         back, once unused for 8 min more, or once that session ends: vma take NAME --wait \
         waits in line for it"
    );
}

#[test]
fn the_holder_renews_its_turn_only_now_and_then() {
    let mut book = held();
    assert_eq!(book.act(M, A, s(1059), s(0), false), Ok(Acted::Same));
    assert!(book.quick(A, s(1059), s(0), false));
    assert!(!book.quick(A, s(1060), s(0), false));
    assert_eq!(book.act(M, A, s(1060), s(0), false), Ok(Acted::Renewed));
    assert_eq!(book.turn.as_ref().unwrap().used, s(1060));
    // A command within the turn's minutes changes nothing; one that may
    // run past them renews it at once, to cover its time.
    assert!(book.quick(A, s(1061), s(599), false));
    assert!(!book.quick(A, s(1061), s(600), false));
    assert_eq!(book.act(M, A, s(1061), s(3600), false), Ok(Acted::Renewed));
    assert!(book.quick(A, s(1062), s(3599), false));
    assert!(!book.quick(A, s(1062), s(3600), false));
    // Nobody else acts quick.
    assert!(!book.quick(B, s(1062), s(0), false));
    // Nor the holder once its turn lapsed.
    assert!(!book.quick(A, s(1061 + 600), s(0), false));
}

#[test]
fn reading_renews_the_holders_turn_alone() {
    let mut book = held();
    assert!(!book.look(A, s(1059)));
    assert!(book.look(A, s(1060)));
    assert!(!book.look(B, s(1200)));
    assert_eq!(book.turn.as_ref().unwrap().used, s(1060));
}

#[test]
fn nobody_stops_a_machine_someone_waits_for() {
    let mut book = held();
    assert_eq!(book.act(M, A, s(1001), s(0), true), Ok(Acted::Same));
    book.take(M, B, "2@2", &waiting("b"), s(1002)).unwrap();
    assert!(!book.quick(A, s(1003), s(0), true));
    assert_eq!(
        book.act(M, A, s(1003), s(0), true),
        Err(
            "b waits in line for t1: vma give hands it over as it is; stop or destroy it only \
             once nobody waits"
                .into()
        )
    );
    // Anything else, still.
    assert_eq!(book.act(M, A, s(1003), s(0), false), Ok(Acted::Same));
}

#[test]
fn a_free_turn_goes_to_the_first_in_line() {
    let mut book = held();
    book.take(M, B, "2@2", &waiting("b"), s(1001)).unwrap();
    book.give(M, A, s(1002));
    assert_eq!(
        book.act(M, C, s(1003), s(0), false),
        Err(
            "t1 is free, but b waits in line for it: vma take NAME --wait waits in line too".into()
        )
    );
    assert_eq!(
        book.take(M, C, "3@3", &ask("c"), s(1003)),
        Err(
            "t1 is free, but b waits in line for it: vma take NAME --wait waits in line too".into()
        )
    );
    // The first in line takes it by a command too, under its name.
    assert_eq!(book.act(M, B, s(1003), s(0), false), Ok(Acted::Took));
    assert_eq!(book.turn.as_ref().unwrap().name.as_deref(), Some("b"));
    assert!(book.line.is_empty());
}

#[test]
fn take_renews_the_holders_turn_with_what_it_asks() {
    let mut book = held();
    let again = Ask {
        purpose: Some("testing #4".into()),
        minutes: 30,
        ..ask("a2")
    };
    assert_eq!(book.take(M, A, "1@9", &again, s(1100)), Ok(Took::Renewed));
    let t = book.turn.unwrap();
    assert_eq!(
        (
            t.name.as_deref(),
            t.purpose.as_deref(),
            t.minutes,
            t.used,
            t.since
        ),
        (Some("a2"), Some("testing #4"), 30, s(1100), s(1000))
    );
}

#[test]
fn take_says_whose_turn_it_is_or_waits_in_line() {
    let mut book = held();
    book.turn.as_mut().unwrap().purpose = Some("testing #4".into());
    assert_eq!(
        book.take(M, B, "2@2", &ask("b"), s(1120)),
        Err(
            "t1 is taken by a for testing #4, for 2 min now; it is free once given back, once \
             unused for 8 min more, or once that session ends: vma take NAME --wait waits in \
             line for it"
                .into()
        )
    );
    assert!(book.line.is_empty());
    assert_eq!(
        book.take(M, B, "2@2", &waiting("b"), s(1120)),
        Ok(Took::Waiting(vec!["a".into()]))
    );
    assert_eq!(
        book.take(M, C, "3@3", &waiting("c"), s(1121)),
        Ok(Took::Waiting(vec!["a".into(), "b".into()]))
    );
    // A new wait of the same session keeps its place.
    assert_eq!(
        book.take(M, B, "2@7", &waiting("b"), s(1122)),
        Ok(Took::Waiting(vec!["a".into()]))
    );
    assert_eq!(book.line[0].waiting, "2@7");
    assert_eq!(book.line[0].since, s(1120));
    // Given back, the first in line takes it, and the next waits for it.
    book.give(M, A, s(1130));
    assert_eq!(
        book.take(M, C, "3@3", &waiting("c"), s(1131)),
        Ok(Took::Waiting(vec!["b".into()]))
    );
    assert_eq!(
        book.take(M, B, "2@7", &waiting("b"), s(1131)),
        Ok(Took::Taken)
    );
    assert_eq!(
        book.take(M, C, "3@3", &waiting("c"), s(1132)),
        Ok(Took::Waiting(vec!["b".into()]))
    );
}

#[test]
fn force_takes_the_turn_from_its_holder() {
    let mut book = held();
    book.take(M, B, "2@2", &waiting("b"), s(1001)).unwrap();
    let force = Ask {
        force: true,
        ..ask("c")
    };
    assert_eq!(book.take(M, C, "3@3", &force, s(1002)), Ok(Took::Taken));
    assert_eq!(book.turn.as_ref().unwrap().caller, C);
    let last = book.last.clone().unwrap();
    assert_eq!(
        (last.name.as_deref(), last.how),
        (Some("a"), End::Taken(Some("c".into())))
    );
    // The line stays as it was.
    assert_eq!(book.line.len(), 1);
    // Its old holder is told what happened.
    assert_eq!(
        book.act(M, A, s(1062), s(0), false),
        Err(
            "your turn on t1 was taken by c 1 min ago; t1 is taken by c, for 1 min now; it is \
             free once given back, once unused for 9 min more, or once that session ends: vma \
             take NAME --wait waits in line for it"
                .into()
        )
    );
}

#[test]
fn a_holder_whose_turn_lapsed_and_went_on_is_told() {
    let mut book = held();
    book.tidy(s(1600), &everyone);
    assert_eq!(book.take(M, B, "2@2", &ask("b"), s(1700)), Ok(Took::Taken));
    let refused = book.act(M, A, s(1760), s(0), false).unwrap_err();
    assert!(refused.starts_with("your turn on t1 lapsed 2 min ago, unused; t1 is taken by b"));
}

#[test]
fn give_ends_the_holders_turn_alone() {
    let mut book = held();
    assert_eq!(
        book.give(M, B, s(1001)),
        Gave::Nothing("t1 is taken by a, not by you: nothing to give".into())
    );
    let Gave::Given(t) = book.give(M, A, s(1100)) else {
        panic!("given")
    };
    assert_eq!(t.since, s(1000));
    assert_eq!(book.turn, None);
    let last = book.last.clone().unwrap();
    assert_eq!((last.how, last.ended), (End::Given, s(1100)));
    assert_eq!(
        book.give(M, A, s(1160)),
        Gave::Nothing("your turn on t1 was given back 1 min ago: nothing to give".into())
    );
    assert_eq!(
        book.give(M, B, s(1160)),
        Gave::Nothing("nobody has t1's turn: nothing to give".into())
    );
}

#[test]
fn give_leaves_the_line() {
    let mut book = held();
    book.take(M, B, "2@2", &waiting("b"), s(1001)).unwrap();
    assert_eq!(
        book.give(M, B, s(1002)),
        Gave::Nothing("you left the line for t1".into())
    );
    assert!(book.line.is_empty());
}

#[test]
fn status_says_the_turn_the_line_and_the_last_turn() {
    let mut book = Book::default();
    assert_eq!(book.lines(A, s(1000)), [("turn", "free".to_string())]);
    book = held();
    book.turn.as_mut().unwrap().purpose = Some("testing #4".into());
    book.take(M, B, "2@2", &waiting("b"), s(1001)).unwrap();
    book.act(M, C, s(1001), s(0), false).unwrap_err();
    book.line.push(Waiter {
        name: None,
        caller: C.into(),
        waiting: "3@3".into(),
        since: s(1002),
    });
    book.last = Some(Last {
        name: Some("z".into()),
        caller: "9@9".into(),
        since: s(1),
        ended: s(900),
        how: End::Given,
    });
    assert_eq!(
        book.lines(A, s(1130)),
        [
            (
                "turn",
                "a (yours), for testing #4, for 2 min now; free once unused for 7 min more".into()
            ),
            ("waiting", "b, a session that gave no name".into()),
            ("last turn", "z, given back 3 min ago".into()),
        ]
    );
    assert_eq!(
        book.lines(B, s(1130))[1],
        ("waiting", "b (you), a session that gave no name".into())
    );
}

#[test]
fn every_end_reads_in_words() {
    let last = |how| Last {
        name: Some("a".into()),
        caller: A.into(),
        since: s(0),
        ended: s(100),
        how,
    };
    assert_eq!(last(End::Lapsed).ending(s(160)), "lapsed 1 min ago, unused");
    assert_eq!(
        last(End::Gone).ending(s(100)),
        "ended with its session 0 s ago"
    );
    assert_eq!(
        last(End::Taken(None)).ending(s(100)),
        "taken by a session that gave no name 0 s ago"
    );
}

#[test]
fn a_taker_hears_how_its_turn_ends_and_how_the_last_one_did() {
    let mut book = Book {
        last: Some(Last {
            name: Some("b".into()),
            caller: B.into(),
            since: s(1),
            ended: s(940),
            how: End::Lapsed,
        }),
        ..Book::default()
    };
    book.take(M, A, "1@1", &ask("a"), s(1000)).unwrap();
    assert_eq!(
        book.taken(M, A, s(1000)),
        [
            "t1 is yours, a: vma give hands it back; unused for 10 min, it lapses",
            "the last turn: b, lapsed 1 min ago, unused",
        ]
    );
    // One's own last turn is no news.
    book.last.as_mut().unwrap().caller = A.into();
    assert_eq!(book.taken(M, A, s(1000)).len(), 1);
    let mut book = Book::default();
    book.act(M, A, s(1000), s(0), false).unwrap();
    assert_eq!(
        book.took(M, A, s(1000)),
        [
            "t1's turn is yours now, as nobody held it: vma take NAME gives others your name, vma \
          give hands it back; unused for 10 min, it lapses"
        ]
    );
}

fn window(title: &str, age: Option<u64>) -> Window {
    Window {
        title: title.into(),
        program: "p".into(),
        front: false,
        minimized: false,
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        age,
    }
}

#[test]
fn a_turn_left_open_the_windows_that_opened_in_it() {
    // The turn ran from 700 s to 800 s; it is 1000 s now.
    let windows = [
        window("just before", Some(300_001)),
        window("at its start", Some(300_000)),
        window("in it", Some(250_000)),
        window("seen late, at its end", Some(199_500)),
        window("after", Some(199_499)),
        window("unknown", None),
    ];
    let titles: Vec<&str> = opened(&windows, s(700), s(800), s(1000))
        .iter()
        .map(|w| w.title.as_str())
        .collect();
    assert_eq!(titles, ["at its start", "in it", "seen late, at its end"]);
}

#[test]
fn spans_read_in_words() {
    assert_eq!(span(s(0)), "0 s");
    assert_eq!(span(s(59)), "59 s");
    assert_eq!(span(s(60)), "1 min");
    assert_eq!(span(s(3599)), "59 min");
    assert_eq!(span(s(3600)), "1 h");
    assert_eq!(span(s(3600 + 5 * 60 + 9)), "1 h 5 min");
}
