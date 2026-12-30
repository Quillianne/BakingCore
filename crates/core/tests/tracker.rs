use bakingcore::{
    Tracker,
    model::{EventKind, LeaveReason, Missing, Perspective, Phase, Reading},
};
use bakingcore_protocol::{Message, RawMessage};
use serde_json::{Value, json};

/// Feeds a tracker, one message every 10 ms.
struct Game {
    tracker: Tracker,
    now: u64,
    guid: Option<&'static str>,
}

impl Game {
    fn new(guid: Option<&'static str>) -> Self {
        let mut tracker = Tracker::default();
        tracker.connected(0);
        tracker.take_events();
        Self {
            tracker,
            now: 1_000,
            guid,
        }
    }

    fn send(&mut self, event: &str, mut data: Value) -> Vec<EventKind> {
        if let Some(guid) = self.guid {
            data["MatchGuid"] = guid.into();
        }
        self.now += 10;
        let message = Message::decode(&RawMessage::new(event, data)).unwrap();
        self.tracker.apply(&message, self.now);
        self.events()
    }

    fn events(&mut self) -> Vec<EventKind> {
        let events = self.tracker.take_events();
        events.into_iter().map(|event| event.kind).collect()
    }

    fn state(&mut self, players: Value, replay: bool) -> Vec<EventKind> {
        self.send(
            "UpdateState",
            json!({
                "Players": players,
                "Game": {
                    "Teams": [
                        { "Name": "Blue", "TeamNum": 0, "Score": 1, "ColorPrimary": "1873FF" },
                        { "Name": "Orange", "TeamNum": 1, "Score": 0, "ColorPrimary": "C26418" }
                    ],
                    "TimeSeconds": 182, "Ball": { "Speed": 52.5, "TeamNum": 255 },
                    "bReplay": replay, "Arena": "cs_p",
                    "bHasTarget": true, "Target": { "Name": "Me", "Shortcut": 1, "TeamNum": 0 }
                }
            }),
        )
    }

    fn current(&self) -> &bakingcore::model::Match {
        self.tracker.state().current.as_ref().expect("a match")
    }
}

fn goal(scorer: Option<&str>) -> Value {
    json!({
        "GoalSpeed": if scorer.is_some() { 68.3 } else { 0.0 },
        "GoalTime": 127,
        "Scorer": { "Name": scorer.unwrap_or_default(), "Shortcut": i32::from(scorer.is_some()), "TeamNum": 0 },
        "BallLastTouch": { "Player": { "Name": "Me", "Shortcut": 1, "TeamNum": 0 }, "Speed": 65.2 }
    })
}

fn as_player() -> Value {
    json!([
        { "Name": "Me", "Shortcut": 1, "TeamNum": 0, "bHasCar": true, "Speed": 12.0 },
        { "Name": "Mate", "Shortcut": 2, "TeamNum": 0 },
        { "Name": "Rival", "Shortcut": 5, "TeamNum": 1 }
    ])
}

fn as_spectator() -> Value {
    json!([
        { "Name": "A", "Shortcut": 1, "TeamNum": 0, "bHasCar": true, "Boost": 40 },
        { "Name": "B", "Shortcut": 5, "TeamNum": 1, "bHasCar": true, "bDemolished": true,
          "Attacker": { "Name": "A", "Shortcut": 1, "TeamNum": 0 } },
        { "Name": "C", "Shortcut": 6, "TeamNum": 1 }
    ])
}

/// The order seen in a capture of the game: the goal comes again at the end of
/// its replay, and no event frames the replay.
#[test]
fn a_goal_counts_once_even_without_replay_events() {
    let mut game = Game::new(Some("A"));
    game.state(as_spectator(), false);
    assert!(matches!(
        game.send("GoalScored", goal(Some("Me")))[..],
        [EventKind::GoalScored(_)]
    ));
    assert_eq!(game.current().phase, Phase::Goal);

    game.state(as_spectator(), false);
    assert_eq!(
        game.state(as_spectator(), true),
        [EventKind::GoalReplayStarted]
    );
    assert_eq!(game.current().phase, Phase::GoalReplay);
    assert!(matches!(
        game.send("GoalScored", goal(None))[..],
        [EventKind::GoalReplayed(_)]
    ));
    assert_eq!(
        game.send("CountdownBegin", json!({})),
        [EventKind::GoalReplayEnded, EventKind::CountdownStarted]
    );
    assert_eq!(game.state(as_spectator(), false), []);
    assert_eq!(
        game.send("RoundStarted", json!({})),
        [EventKind::RoundStarted]
    );
}

/// States arrive on their own schedule, so the flag they carry can be behind
/// the events that announce the same change.
#[test]
fn a_late_state_does_not_undo_a_replay_event() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    game.send("GoalScored", goal(Some("Me")));

    assert_eq!(
        game.send("GoalReplayStart", json!({})),
        [EventKind::GoalReplayStarted]
    );
    assert_eq!(game.state(as_player(), false), []);
    assert_eq!(game.state(as_player(), true), []);
    assert_eq!(game.current().phase, Phase::GoalReplay);

    assert!(matches!(
        game.send("GoalScored", goal(Some("Me")))[..],
        [EventKind::GoalReplayed(_)]
    ));
    assert_eq!(
        game.send("GoalReplayEnd", json!({})),
        [EventKind::GoalReplayEnded]
    );
    assert_eq!(game.state(as_player(), true), []);
    assert_eq!(game.state(as_player(), false), []);
    assert_eq!(game.current().phase, Phase::Countdown);
}

#[test]
fn a_player_sees_the_boost_of_their_team() {
    let mut game = Game::new(None);
    let mut players = as_player();
    // Behind the player in the list, or before them.
    players[1]["bHasCar"] = true.into();
    players[1]["Boost"] = 64.into();
    for _ in 0..2 {
        game.state(players.clone(), false);
        let current = game.current();
        assert_eq!(current.perspective, Perspective::Player);
        assert_eq!(current.local_player, Some(1));
        let mate = current.players.iter().find(|p| p.name == "Mate").unwrap();
        assert_eq!(mate.car.value().unwrap().boost, 64);
        assert_eq!(current.players[2].car, Reading::Missing(Missing::Hidden));
        players.as_array_mut().unwrap().swap(0, 1);
    }

    players[1].as_object_mut().unwrap().remove("bHasCar");
    game.state(players, false);
    assert_eq!(game.current().players[1].car.value().unwrap().boost, 64);
}

#[test]
fn explains_why_a_car_is_missing() {
    let mut game = Game::new(None);
    game.state(as_player(), false);
    let current = game.current();
    assert_eq!(current.perspective, Perspective::Player);
    assert_eq!(current.local_player, Some(1));
    // The game leaves out a boost of zero.
    assert_eq!(current.players[0].car.value().unwrap().boost, 0);
    assert_eq!(current.players[2].car, Reading::Missing(Missing::Hidden));
    assert_eq!(current.ball.team, None);

    let mut game = Game::new(None);
    game.state(as_spectator(), false);
    let current = game.current();
    assert_eq!(current.perspective, Perspective::Spectator);
    assert_eq!(current.local_player, None);
    let demolished = current.players[1].car.value().unwrap();
    assert!(demolished.demolished);
    assert_eq!(demolished.demolished_by.as_ref().unwrap().name, "A");
    assert_eq!(current.players[2].car, Reading::Missing(Missing::NoCar));
}

#[test]
fn a_player_without_an_item_has_none() {
    let mut game = Game::new(None);
    let mut players = as_player();
    for (sent, expected) in [("Boot", Some("Boot")), ("None", None), ("", None)] {
        players[0]["PickupClass"] = sent.into();
        game.state(players.clone(), false);
        let car = game.current().players[0].car.value().unwrap();
        assert_eq!(car.item.as_deref(), expected, "{sent:?}");
    }
}

#[test]
fn follows_a_match_from_start_to_finish() {
    let mut game = Game::new(Some("A"));
    assert_eq!(
        game.send("MatchCreated", json!({})),
        [EventKind::MatchStarted]
    );
    assert!(!game.current().joined_in_progress);
    assert_eq!(game.current().phase, Phase::Waiting);
    game.send("MatchInitialized", json!({}));
    game.send("CountdownBegin", json!({}));
    game.send("RoundStarted", json!({}));
    game.state(as_player(), false);
    assert_eq!(
        game.send("MatchEnded", json!({ "WinnerTeamNum": 0 })),
        [EventKind::MatchEnded { winner: Some(0) }]
    );
    game.state(as_player(), false);
    assert_eq!(game.current().phase, Phase::Ended);
    game.send("PodiumStart", json!({}));
    assert_eq!(
        game.send("MatchDestroyed", json!({})),
        [EventKind::MatchLeft {
            reason: LeaveReason::Left
        }]
    );

    // A state sent just before the end must not bring the match back.
    assert_eq!(game.state(as_player(), false), []);
    assert_eq!(game.tracker.state().current, None);
}

/// Behind the final score, the game shows the goals again.
#[test]
fn replays_shown_after_the_end_change_nothing() {
    // With or without the events that frame a replay.
    for framed in [true, false] {
        let mut game = Game::new(Some("A"));
        game.state(as_player(), false);
        game.send("MatchEnded", json!({ "WinnerTeamNum": 0 }));
        game.state(as_player(), false);
        let end = game.current().clone();

        for _ in 0..2 {
            if framed {
                assert_eq!(game.send("GoalReplayStart", json!({})), []);
            }
            for clock in [250, 249, 248, 247] {
                assert_eq!(game.second_of_replay(clock), []);
            }
            game.send("RoundStarted", json!({}));
            game.send("ClockUpdatedSeconds", json!({ "TimeSeconds": 246 }));
            game.send("StatfeedEvent", json!({ "EventName": "Goal" }));
            game.send("GoalScored", goal(Some("Me")));
            if framed {
                game.send("GoalReplayWillEnd", json!({}));
                game.send("GoalReplayEnd", json!({}));
            }
            assert_eq!(game.current(), &end, "framed: {framed}");
        }
        assert_eq!(
            game.send("PodiumStart", json!({})),
            [EventKind::PodiumStarted]
        );
        game.second_of_replay(250);
        assert_eq!(game.current().phase, Phase::Podium);

        // The next match is followed as usual.
        game.guid = Some("B");
        game.send("MatchCreated", json!({}));
        game.send("CountdownBegin", json!({}));
        game.send("RoundStarted", json!({}));
        assert_eq!(game.current().phase, Phase::Playing);
    }
}

#[test]
fn what_happens_in_a_replay_after_the_end_is_marked() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    game.send("MatchEnded", json!({ "WinnerTeamNum": 0 }));
    let stat = RawMessage::new(
        "StatfeedEvent",
        json!({ "MatchGuid": "A", "EventName": "MVP" }),
    );
    let stat = Message::decode(&stat).unwrap();
    for replay in [false, true] {
        if replay {
            game.second_of_replay(250);
        }
        game.tracker.apply(&stat, game.now);
        assert_eq!(game.tracker.take_events()[0].in_replay, replay);
    }
    assert!(matches!(
        game.send("GoalScored", goal(Some("Me")))[..],
        [EventKind::GoalReplayed(_)]
    ));
}

#[test]
fn the_end_counts_during_the_replay_of_the_last_goal() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    game.send("GoalScored", goal(Some("Me")));
    game.state(as_player(), true);
    let end = RawMessage::new(
        "MatchEnded",
        json!({ "MatchGuid": "A", "WinnerTeamNum": 0 }),
    );
    game.tracker
        .apply(&Message::decode(&end).unwrap(), game.now);
    let events = game.tracker.take_events();
    let end = events.last().unwrap();
    assert_eq!(end.kind, EventKind::MatchEnded { winner: Some(0) });
    assert!(!end.in_replay);
}

#[test]
fn a_connection_made_after_the_end_finds_a_match_that_is_over() {
    let mut game = Game::new(Some("A"));
    for _ in 0..4 {
        game.send(
            "UpdateState",
            json!({ "Game": {
                "Teams": [{ "Name": "Blue", "TeamNum": 0, "Score": 1 }],
                "bReplay": true, "bHasWinner": true, "Winner": "Blue"
            } }),
        );
        assert_eq!(game.current().phase, Phase::Ended);
        assert_eq!(game.current().winner, Some(0));
    }
}

#[test]
fn another_game_may_begin_after_the_end_without_a_new_match() {
    let mut game = Game::new(None);
    game.state(as_player(), false);
    game.send("MatchEnded", json!({ "WinnerTeamNum": 0 }));
    game.second_of_replay(250);
    game.state(as_player(), false);
    game.send("CountdownBegin", json!({}));
    game.send("RoundStarted", json!({}));
    assert_eq!(game.current().phase, Phase::Playing);
}

#[test]
fn a_cancelled_match_has_no_winner() {
    let mut game = Game::new(None);
    game.state(as_player(), false);
    assert_eq!(
        game.send("MatchEnded", json!({ "WinnerTeamNum": -1 })),
        [EventKind::MatchEnded { winner: None }]
    );
}

#[test]
fn a_name_only_tells_the_winner_when_one_team_has_it() {
    let end = |names: [&str; 2], winner: &str| {
        json!({ "Game": {
            "Teams": [
                { "Name": names[0], "TeamNum": 0, "Score": 0 },
                { "Name": names[1], "TeamNum": 1, "Score": 1 }
            ],
            "bHasWinner": true, "Winner": winner
        } })
    };
    for (names, winner, expected) in [
        (["Blue", "Orange"], "Orange", Some(1)),
        (["Team", "Team"], "Team", None),
        (["", ""], "", None),
    ] {
        let mut game = Game::new(Some("A"));
        game.state(as_player(), false);
        game.send("UpdateState", end(names, winner));
        assert_eq!(game.current().winner, expected, "{names:?}");
        game.send("MatchEnded", json!({ "WinnerTeamNum": 1 }));
        game.send("UpdateState", end(names, winner));
        assert_eq!(game.current().winner, Some(1), "{names:?}");
    }
}

#[test]
fn notices_a_new_match_without_a_goodbye() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    assert!(game.current().joined_in_progress);
    game.guid = Some("B");
    let replaced = EventKind::MatchLeft {
        reason: LeaveReason::Replaced,
    };
    assert_eq!(
        game.send("MatchCreated", json!({})),
        [replaced.clone(), EventKind::MatchStarted]
    );
    assert_eq!(game.current().key, "B");

    let mut offline = Game::new(None);
    offline.state(as_player(), false);
    assert_eq!(
        offline.send("MatchCreated", json!({})),
        [replaced, EventKind::MatchStarted]
    );
}

/// The order seen in a capture of the game: the players leave just after the
/// match is over, and nothing says which match it was.
#[test]
fn players_who_leave_after_the_end_begin_no_match() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    game.send("MatchDestroyed", json!({}));

    game.guid = None;
    let gone = json!({ "PlayerName": "Me", "PrimaryId": "Epic|1|0" });
    assert_eq!(game.send("PlayerLeft", gone.clone()), []);
    assert_eq!(game.tracker.state().current, None);

    game.now += 60_000;
    assert_eq!(game.send("PlayerLeft", gone), []);
    assert_eq!(game.tracker.state().current, None);
}

/// An online match counts before all its players are there.
#[test]
fn a_match_that_waits_for_its_players_counts() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    game.send("MatchDestroyed", json!({}));

    game.guid = Some("B");
    assert_eq!(
        game.send("MatchCreated", json!({})),
        [EventKind::MatchStarted]
    );
    game.send(
        "PlayerJoined",
        json!({ "PlayerName": "Me", "PrimaryId": "Epic|1|0" }),
    );
    assert_eq!(game.current().key, "B");
    assert_eq!(game.current().phase, Phase::Waiting);
}

#[test]
fn keeps_an_online_match_through_a_short_cut() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    game.tracker.disconnected(5_000);
    assert!(!game.tracker.expire(6_000));
    game.tracker.connected(7_000);
    assert_eq!(
        game.events(),
        [EventKind::Disconnected, EventKind::Connected]
    );
    assert_eq!(game.state(as_player(), false), []);

    game.tracker.disconnected(10_000);
    assert!(game.tracker.expire(60_000));
    assert_eq!(game.tracker.state().current, None);
}

#[test]
fn nothing_counts_in_a_replay_file() {
    let mut game = Game::new(None);
    game.send(
        "ReplayCreated",
        json!({ "FileName": "final", "Date": "2026-01-01" }),
    );
    game.send("RoundStarted", json!({}));
    game.state(as_spectator(), true);
    assert_eq!(game.current().phase, Phase::Playing);
    assert!(matches!(
        game.send("GoalScored", goal(Some("Me")))[..],
        [EventKind::GoalReplayed(_)]
    ));
}

impl Game {
    /// A second of a replay, whatever kind it is.
    fn second_of_replay(&mut self, clock: i64) -> Vec<EventKind> {
        self.now += 990;
        self.send(
            "UpdateState",
            json!({
                "Players": as_spectator(),
                "Game": { "TimeSeconds": clock, "bReplay": true, "Frame": 30, "Elapsed": 1.0 }
            }),
        )
    }

    fn replay_name(&self) -> Option<&str> {
        let replay = self.current().saved_replay.as_ref()?;
        Some(&replay.file_name)
    }
}

#[test]
fn recognises_a_replay_file_opened_before_the_connection() {
    let mut game = Game::new(Some("A"));
    game.second_of_replay(200);
    game.second_of_replay(199);
    assert_eq!(game.replay_name(), None);
    let events = game.second_of_replay(198);
    assert!(matches!(events.last(), Some(EventKind::ReplayLoaded(_))));
    assert_eq!(game.replay_name(), Some(""));
    assert_eq!(game.current().phase, Phase::Playing);
    // A goal of the file is still not one of a match.
    assert!(matches!(
        game.send("GoalScored", goal(Some("Me")))[..],
        [EventKind::GoalReplayed(_)]
    ));
    game.second_of_replay(197);
    assert_eq!(game.current().phase, Phase::Playing);

    // Or as soon as a round begins in it.
    let mut game = Game::new(Some("A"));
    game.second_of_replay(200);
    game.send("CountdownBegin", json!({}));
    game.second_of_replay(200);
    game.send("RoundStarted", json!({}));
    assert_eq!(game.replay_name(), Some(""));
}

#[test]
fn recognises_a_replay_file_that_the_game_opens_again() {
    for guid in [Some("A"), None] {
        let mut game = Game::new(guid);
        let file = json!({ "FileName": "final", "Date": "2026-01-01" });
        game.send("ReplayCreated", file);
        game.second_of_replay(200);
        game.send("MatchDestroyed", json!({}));
        game.send("MatchCreated", json!({}));
        assert_eq!(game.replay_name(), None);
        game.second_of_replay(195);
        assert_eq!(game.replay_name(), Some("final"));
    }
}

#[test]
fn the_replay_of_a_goal_is_not_a_replay_file() {
    // Joined during the replay: its clock does not move.
    let mut game = Game::new(Some("A"));
    game.send("MatchCreated", json!({}));
    for _ in 0..12 {
        game.second_of_replay(200);
    }
    assert_eq!(game.replay_name(), None);
    assert_eq!(game.current().phase, Phase::GoalReplay);
    game.send("CountdownBegin", json!({}));
    game.state(as_spectator(), false);
    game.send("RoundStarted", json!({}));
    assert_eq!(game.replay_name(), None);

    // Nor is any other, even if the clock did move.
    game.send("GoalScored", goal(Some("Me")));
    for clock in (100..130).rev() {
        game.second_of_replay(clock);
    }
    assert_eq!(game.replay_name(), None);
    assert_eq!(game.current().phase, Phase::GoalReplay);
}

#[test]
fn goes_back_to_the_match_after_a_mistake() {
    let mut game = Game::new(Some("A"));
    for clock in [200, 199, 198] {
        game.second_of_replay(clock);
    }
    assert!(game.replay_name().is_some());
    game.state(as_spectator(), false);
    assert_eq!(game.replay_name(), None);
    assert!(matches!(
        game.send("GoalScored", goal(Some("Me")))[..],
        [EventKind::GoalScored(_)]
    ));
}

/// While the ball touches the crossbar, the game sends the hit again and again.
#[test]
fn a_ball_that_rolls_on_the_crossbar_hits_it_once() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    let hit = |force: f64| {
        json!({
            "BallLocation": { "X": 0, "Y": 5120, "Z": 642 },
            "BallSpeed": 90.0,
            "ImpactForce": force,
            "BallLastTouch": { "Player": { "Name": "Me", "Shortcut": 1, "TeamNum": 0 }, "Speed": 90.0 }
        })
    };
    // The first one has the force of the impact.
    assert!(matches!(
        game.send("CrossbarHit", hit(40.0))[..],
        [EventKind::CrossbarHit { impact_force, .. }] if impact_force == 40.0
    ));
    // Longer than the quiet that ends a contact, but never quiet.
    for _ in 0..100 {
        assert_eq!(game.send("CrossbarHit", hit(1.0)), []);
        game.state(as_player(), false);
    }

    game.now += 500;
    assert!(matches!(
        game.send("CrossbarHit", hit(30.0))[..],
        [EventKind::CrossbarHit { .. }]
    ));
}

/// Plugins read this JSON, so its shape is part of the contract.
#[test]
fn writes_the_public_shape() {
    let mut game = Game::new(Some("A"));
    game.state(as_player(), false);
    let state = serde_json::to_value(game.tracker.state()).unwrap();
    assert_eq!(state["connection"], "connected");
    assert_eq!(state["match"]["phase"], "playing");
    assert_eq!(state["match"]["joinedInProgress"], true);
    assert_eq!(state["match"]["teams"][0]["primaryColor"], "#1873FF");
    assert_eq!(
        state["match"]["players"][0]["car"]["value"]["onGround"],
        false
    );
    assert_eq!(
        state["match"]["players"][2]["car"],
        json!({ "missing": "hidden" })
    );

    let message = RawMessage::new("GoalScored", goal(Some("Me")));
    game.tracker
        .apply(&Message::decode(&message).unwrap(), 2_000);
    let event = serde_json::to_value(&game.tracker.take_events()[0]).unwrap();
    assert_eq!(event["type"], "goalScored");
    assert_eq!(event["inReplay"], false);
    assert_eq!(event["matchKey"], "A");
    assert_eq!(event["data"]["roundSeconds"], 127.0);
    assert_eq!(event["data"]["scorer"]["name"], "Me");
}
