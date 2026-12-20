//! Tests of a session's post-processing: a job from its message to its
//! text, its place in the queue, what is refused and in which order, its
//! cancel, and the session's end. In a file of their own because
//! `session/tests.rs` would be past 2000 lines with them (rule 7 of
//! AGENTS.md); the fake post-processing they run on is there.

use super::*;

#[test]
fn hello_names_what_the_server_post_processes_with() {
    let fake = TestPostProcessing::new();
    let mut rig = Rig::build(
        TestEngines::with_places(1),
        fake.clone(),
        limits(),
        0,
        "offer",
    );
    let models = rig.engines.offer();
    assert!(!fake.offer().is_empty());
    assert_eq!(
        rig.got(),
        vec![Server::Hello {
            protocol: PROTOCOL,
            server: "testserver".to_string(),
            version: "0.0.0".to_string(),
            models,
            limits: limits(),
            post_process: fake.offer(),
        }]
    );
}

#[test]
fn a_job_goes_to_its_model_as_it_came_and_its_text_comes_back() {
    let (mut rig, fake) = Rig::post_processing(0, "job");
    let sent = Job {
        text: "heute ist ein schöner tag".to_string(),
        instruction: Some("mach daraus eine Liste".to_string()),
        prompts: vec![JobPrompt {
            name: "Clean Up".to_string(),
            text: "Correct the punctuation.".to_string(),
        }],
        known_terms: vec!["DanyWhere".to_string()],
        time_limit_ms: 60_000,
        ..Job::default()
    };
    rig.say(App::PostProcess {
        id: 5,
        model: own_model(),
        requires: Vec::new(),
        job: sent.clone(),
    });
    // The job is with the queue, and nothing is said while it runs.
    assert_eq!(
        fake.handed(),
        vec![Handed {
            warm: false,
            model: own_model(),
            job: sent
        }]
    );
    assert_eq!(rig.got(), nothing());
    fake.tell(0, JobEvent::Done(result("Heute ist ein schöner Tag.")));
    assert_eq!(
        rig.got(),
        vec![post_processed(5, "Heute ist ein schöner Tag.")]
    );

    // Its number is free again. A job for a provider goes the same way,
    // with the key that came along.
    rig.say(post_process(5, forwarded_model(), "noch einer"));
    assert_eq!(
        fake.handed().get(1),
        Some(&Handed {
            warm: false,
            model: forwarded_model(),
            job: job("noch einer")
        })
    );
    fake.tell(1, JobEvent::Done(result("Noch einer.")));
    assert_eq!(rig.got(), vec![post_processed(5, "Noch einer.")]);
    // A job that has ended is not cancelled.
    rig.say(App::Ping { id: 1 });
    assert_eq!(rig.got(), vec![Server::Pong { id: 1 }]);
    assert_eq!(fake.cancelled(), none_cancelled());
}

#[test]
fn a_job_that_waits_is_told_its_place_each_time_it_changes() {
    let (mut rig, fake) = Rig::post_processing(0, "queued");
    rig.say(post_process(1, own_model(), "eins"));
    fake.tell(0, JobEvent::Queued(2));
    fake.tell(0, JobEvent::Queued(1));
    assert_eq!(
        rig.got(),
        vec![
            Server::PostProcessQueued { id: 1, position: 2 },
            Server::PostProcessQueued { id: 1, position: 1 },
        ]
    );
    fake.tell(0, JobEvent::Done(result("Eins.")));
    assert_eq!(rig.got(), vec![post_processed(1, "Eins.")]);
    // After its last word nothing more is said of a job, whatever comes.
    fake.tell(0, JobEvent::Queued(1));
    fake.tell(0, JobEvent::Done(result("Noch einmal.")));
    assert_eq!(rig.got(), nothing());
}

#[test]
fn what_a_job_is_told_while_it_is_handed_in_is_passed_on_too() {
    let (mut rig, fake) = Rig::post_processing(0, "at once");
    // A job that joins a queue is told its place before the session has
    // it back: it is an operation all the same.
    fake.tell_next(JobEvent::Queued(3));
    rig.say(post_process(1, own_model(), "eins"));
    rig.say(post_process(1, own_model(), "dieselbe nummer"));
    assert_eq!(
        rig.got(),
        vec![
            Server::PostProcessQueued { id: 1, position: 3 },
            refused(ErrorCode::DuplicateOperation, 1),
        ]
    );
    fake.tell(0, JobEvent::Done(result("Eins.")));
    // One that is over before the session has it back is answered, and its
    // number free.
    fake.tell_next(JobEvent::Done(result("Zwei.")));
    rig.say(post_process(2, own_model(), "zwei"));
    rig.say(post_process(2, own_model(), "drei"));
    assert_eq!(
        rig.got(),
        vec![post_processed(1, "Eins."), post_processed(2, "Zwei.")]
    );
    assert_eq!(fake.handed().len(), 3);
    assert_eq!(fake.cancelled(), none_cancelled());
}

#[test]
fn a_job_that_ran_and_failed_is_answered_with_its_reason_and_its_status() {
    let (mut rig, fake) = Rig::post_processing(0, "failed");
    rig.say(post_process(1, forwarded_model(), "eins"));
    fake.tell(
        0,
        failed(
            ErrorCode::PostProcessFailed,
            Some(JobFailure::Status),
            Some(503),
        ),
    );
    rig.say(post_process(2, own_model(), "zwei"));
    fake.tell(
        1,
        failed(
            ErrorCode::PostProcessFailed,
            Some(JobFailure::Timeout),
            None,
        ),
    );
    // What was to run it broke: a code, and no reason.
    rig.say(post_process(3, own_model(), "drei"));
    fake.tell(2, failed(ErrorCode::EngineFailed, None, None));
    assert_eq!(
        rig.got(),
        vec![
            Server::PostProcessFailed {
                id: 1,
                code: ErrorCode::PostProcessFailed,
                reason: Some(JobFailure::Status),
                status: Some(503),
                answer: None,
            },
            Server::PostProcessFailed {
                id: 2,
                code: ErrorCode::PostProcessFailed,
                reason: Some(JobFailure::Timeout),
                status: None,
                answer: None,
            },
            not_post_processed(3, ErrorCode::EngineFailed),
        ]
    );
    // Each number is free again.
    for id in 1..=3 {
        rig.say(post_process(id, own_model(), "noch einmal"));
    }
    assert_eq!(rig.got(), nothing());
    assert_eq!(fake.handed().len(), 6);
}

#[test]
fn a_warm_up_is_handed_in_as_one_and_answered_once_the_model_has_read_it() {
    let (mut rig, fake) = Rig::post_processing(0, "warm");
    let ahead = Job {
        prompts: vec![JobPrompt {
            name: "Clean Up".to_string(),
            text: "Correct the punctuation.".to_string(),
        }],
        ..Job::default()
    };
    rig.say(App::PostProcessWarm {
        id: 7,
        model: own_model(),
        requires: Vec::new(),
        job: ahead.clone(),
    });
    assert_eq!(
        fake.handed(),
        vec![Handed {
            warm: true,
            model: own_model(),
            job: ahead
        }]
    );
    assert_eq!(rig.got(), nothing());
    fake.tell(0, JobEvent::Warmed { ms: 340 });
    assert_eq!(
        rig.got(),
        vec![Server::PostProcessWarmed { id: 7, ms: 340 }]
    );

    // One that failed says why, as a job does, and one a busy model
    // refuses is no operation.
    rig.say(warm_up(7, own_model()));
    fake.tell(
        1,
        failed(
            ErrorCode::PostProcessFailed,
            Some(JobFailure::Unavailable),
            None,
        ),
    );
    fake.refuse_next(ErrorCode::QueueFull);
    rig.say(warm_up(8, own_model()));
    rig.say(App::Cancel { id: 8 });
    assert_eq!(
        rig.got(),
        vec![
            Server::PostProcessFailed {
                id: 7,
                code: ErrorCode::PostProcessFailed,
                reason: Some(JobFailure::Unavailable),
                status: None,
                answer: None,
            },
            not_post_processed(8, ErrorCode::QueueFull),
        ]
    );
    assert_eq!(fake.cancelled(), none_cancelled());
}

#[test]
fn a_job_is_refused_for_the_first_reason_in_the_order_of_the_checks() {
    // A session whose messages of a post-processing may have 240 bytes,
    // with one job under way as number 1.
    let (mut rig, fake) = Rig::post_processing(240, "order");
    rig.say(post_process(1, own_model(), "eins"));
    let unknown = JobModel::Own {
        id: "gemma-4-27b".to_string(),
    };
    let long = "viel zu lang ".repeat(40);
    let later = vec!["selection_ranges".to_string()];
    for warm in [false, true] {
        let message = |id: OpId, requires: &[String], text: &str| {
            let (model, requires, job) = (unknown.clone(), requires.to_vec(), job(text));
            if warm {
                App::PostProcessWarm {
                    id,
                    model,
                    requires,
                    job,
                }
            } else {
                App::PostProcess {
                    id,
                    model,
                    requires,
                    job,
                }
            }
        };
        // Everything is wrong with the first one. What it needs of a later
        // build is said first, …
        rig.say(message(1, &later, &long));
        // … then its size, …
        rig.say(message(1, &[], &long));
        // … then its number, as an error of the session like a run's, …
        rig.say(message(1, &[], "kurz"));
        // … and its model last.
        rig.say(message(2, &[], "kurz"));
        assert_eq!(
            rig.got(),
            vec![
                not_post_processed(1, ErrorCode::UnmetRequirement),
                not_post_processed(1, ErrorCode::RequestTooLarge),
                refused(ErrorCode::DuplicateOperation, 1),
                not_post_processed(2, ErrorCode::UnknownModel),
            ],
            "warm-up: {warm}"
        );
    }
    // Only the job under way ever reached the queue.
    assert_eq!(fake.handed().len(), 1);
    assert_eq!(fake.cancelled(), none_cancelled());
}

#[test]
fn what_the_queue_refuses_is_answered_with_its_code_and_is_no_operation() {
    let (mut rig, fake) = Rig::post_processing(0, "refused");
    // A model the server doesn't hold, a provider it doesn't hand on to,
    // and a queue that is full.
    rig.say(post_process(
        1,
        JobModel::Own {
            id: "gemma-4-27b".to_string(),
        },
        "eins",
    ));
    rig.say(post_process(
        2,
        JobModel::Forwarded {
            provider: "openrouter".to_string(),
            model: "nemotron-3.5-super".to_string(),
            api_key: Secret::new("sk-or-secret"),
        },
        "zwei",
    ));
    fake.refuse_next(ErrorCode::QueueFull);
    rig.say(post_process(3, own_model(), "drei"));
    fake.refuse_next(ErrorCode::QueueFull);
    rig.say(warm_up(4, own_model()));
    assert_eq!(
        rig.got(),
        vec![
            not_post_processed(1, ErrorCode::UnknownModel),
            not_post_processed(2, ErrorCode::NotForwarded),
            not_post_processed(3, ErrorCode::QueueFull),
            not_post_processed(4, ErrorCode::QueueFull),
        ]
    );
    assert_eq!(fake.handed().len(), 0);
    // None of them is an operation: every number is free, and there is
    // nothing to cancel.
    for id in 1..=4 {
        rig.say(App::Cancel { id });
        rig.say(post_process(id, own_model(), "noch einmal"));
    }
    assert_eq!(rig.got(), nothing());
    assert_eq!(fake.handed().len(), 4);
    assert_eq!(fake.cancelled(), none_cancelled());
}

#[test]
fn a_cancel_drops_a_job_in_the_queue_frees_its_number_and_nothing_more_is_said_of_it() {
    let (mut rig, fake) = Rig::post_processing(0, "cancel");
    rig.say(post_process(1, own_model(), "eins"));
    fake.tell(0, JobEvent::Queued(1));
    rig.say(App::Cancel { id: 1 });
    // The cancel reaches the queue, and has no answer.
    assert_eq!(fake.cancelled(), vec![0]);
    assert_eq!(
        rig.got(),
        vec![Server::PostProcessQueued { id: 1, position: 1 }]
    );
    // Whatever is still said of the job goes nowhere.
    fake.tell(0, JobEvent::Queued(1));
    fake.tell(0, JobEvent::Done(result("Eins.")));
    assert_eq!(rig.got(), nothing());

    // Its number is free at once, for a job or anything else.
    rig.say(warm_up(1, own_model()));
    rig.say(App::Cancel { id: 1 });
    assert_eq!(fake.cancelled(), vec![0, 1]);
    fake.tell(1, JobEvent::Warmed { ms: 5 });
    rig.say(post_process(1, own_model(), "zwei"));
    fake.tell(2, JobEvent::Done(result("Zwei.")));
    assert_eq!(rig.got(), vec![post_processed(1, "Zwei.")]);
    // A cancel of what has ended is nothing, for the queue too.
    rig.say(App::Cancel { id: 1 });
    rig.say(App::Cancel { id: 99 });
    assert_eq!(rig.got(), nothing());
    assert_eq!(fake.cancelled(), vec![0, 1]);
}

#[test]
fn when_the_session_ends_its_jobs_are_cancelled() {
    // The connection is gone.
    let (mut rig, fake) = Rig::post_processing(0, "closed");
    rig.say(post_process(1, own_model(), "eins"));
    rig.say(warm_up(2, own_model()));
    rig.say(post_process(3, forwarded_model(), "drei"));
    fake.tell(2, JobEvent::Done(result("Drei.")));
    assert_eq!(rig.got(), vec![post_processed(3, "Drei.")]);
    rig.session.close();
    // Both that were under way, and not the one that had ended.
    let mut cancelled = fake.cancelled();
    cancelled.sort_unstable();
    assert_eq!(cancelled, vec![0, 1]);
    fake.tell(0, JobEvent::Done(result("Eins.")));
    fake.tell(1, JobEvent::Warmed { ms: 5 });
    assert_eq!(rig.got(), nothing());

    // The session is dropped.
    let (mut rig, fake) = Rig::post_processing(0, "dropped");
    rig.say(post_process(1, own_model(), "eins"));
    let Rig { session, .. } = rig;
    assert_eq!(fake.cancelled(), none_cancelled());
    drop(session);
    assert_eq!(fake.cancelled(), vec![0]);

    // The session went silent: no message, not even a sign of life.
    let (mut rig, fake) = Rig::post_processing(0, "silent");
    rig.say(post_process(1, own_model(), "eins"));
    assert_eq!(rig.later(59), Verdict::Open);
    assert_eq!(fake.cancelled(), none_cancelled());
    assert_eq!(rig.later(1), Verdict::Close);
    assert_eq!(fake.cancelled(), vec![0]);
    assert_eq!(
        rig.got(),
        vec![Server::Error {
            code: ErrorCode::Idle,
            id: None
        }]
    );
}

#[test]
fn a_job_that_waits_or_runs_counts_among_the_operations_a_session_may_have() {
    let (mut rig, fake) = Rig::post_processing(0, "count");
    // Four operations, as many as a session may have open: two jobs, a
    // warm-up and a run that waits for its audio.
    rig.say(post_process(1, own_model(), "eins"));
    rig.say(warm_up(2, own_model()));
    rig.say(run(3));
    rig.say(post_process(4, forwarded_model(), "vier"));
    // A fifth of any kind is one too many, and a number in use is in use
    // whatever has it.
    rig.say(post_process(5, own_model(), "fünf"));
    rig.say(warm_up(5, own_model()));
    rig.say(run(5));
    rig.say(post_process(3, own_model(), "die nummer des laufs"));
    rig.say(run(1));
    assert_eq!(
        rig.got(),
        vec![
            refused(ErrorCode::TooManyOperations, 5),
            refused(ErrorCode::TooManyOperations, 5),
            refused(ErrorCode::TooManyOperations, 5),
            refused(ErrorCode::DuplicateOperation, 3),
            refused(ErrorCode::DuplicateOperation, 1),
        ]
    );
    assert_eq!(fake.handed().len(), 3);
    // A job that was answered makes room, and so does one that was
    // cancelled.
    fake.tell(0, JobEvent::Done(result("Eins.")));
    rig.say(post_process(5, own_model(), "fünf"));
    rig.say(App::Cancel { id: 2 });
    rig.say(post_process(6, own_model(), "sechs"));
    assert_eq!(rig.got(), vec![post_processed(1, "Eins.")]);
    assert_eq!(fake.handed().len(), 5);
}

#[test]
fn a_message_larger_than_the_limit_is_refused_and_one_at_the_limit_is_taken() {
    let fits = post_process(1, own_model(), "genau so lang");
    let bytes = u32::try_from(fits.to_json().len()).expect("a short message");
    let (mut rig, fake) = Rig::post_processing(bytes, "size");
    // Exactly the limit is within it.
    rig.say(fits);
    assert_eq!(rig.got(), nothing());
    assert_eq!(fake.handed().len(), 1);
    // One byte more is too large, for a job and for a warm-up. What counts
    // are the bytes of the message's text, not its letters.
    rig.say(post_process(2, own_model(), "genau so lang!"));
    rig.say(post_process(3, own_model(), "genau so läng"));
    rig.say(App::PostProcessWarm {
        id: 4,
        model: own_model(),
        requires: Vec::new(),
        job: job(&"x".repeat(bytes as usize)),
    });
    assert_eq!(
        rig.got(),
        vec![
            not_post_processed(2, ErrorCode::RequestTooLarge),
            not_post_processed(3, ErrorCode::RequestTooLarge),
            not_post_processed(4, ErrorCode::RequestTooLarge),
        ]
    );
    assert_eq!(fake.handed().len(), 1);
    // None of them is an operation.
    rig.say(post_process(2, own_model(), "kurz"));
    assert_eq!(rig.got(), nothing());
    assert_eq!(fake.handed().len(), 2);

    // A session without a limit takes a message of any size.
    let (mut rig, fake) = Rig::post_processing(0, "any size");
    rig.say(post_process(1, own_model(), &"lang ".repeat(100_000)));
    assert_eq!(rig.got(), nothing());
    assert_eq!(fake.handed().len(), 1);
}

// A job that carries collected context names the requirement, and this
// build's server takes it as it came, pieces and all.
#[test]
fn a_job_with_collected_context_goes_to_its_model_with_its_pieces() {
    let (mut rig, fake) = Rig::post_processing(0, "pieces");
    let sent = Job {
        text: String::new(),
        instruction: Some("beantworte die Frage".to_string()),
        context: Some(JobContext {
            pieces: vec![danywhere_core::collected_context::ContextPiece {
                text: "Kommst du morgen?".to_string(),
                app: Some("Mail".to_string()),
            }],
            ..JobContext::default()
        }),
        time_limit_ms: 60_000,
        ..Job::default()
    };
    let requires = danywhere_core::server_protocol::required_by(&sent);
    assert_eq!(requires, vec!["collected_context".to_string()]);
    rig.say(App::PostProcess {
        id: 5,
        model: own_model(),
        requires,
        job: sent.clone(),
    });
    assert_eq!(
        fake.handed(),
        vec![Handed {
            warm: false,
            model: own_model(),
            job: sent
        }]
    );
    assert_eq!(rig.got(), nothing());
}
