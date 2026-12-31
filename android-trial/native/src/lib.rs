//! Lets the Android trial app use SmartNote's correction engine, and times it.
use engine::{check::Checker, correct, llm::Llm};
use jni::errors::{Error, ThrowRuntimeExAndDefault};
use jni::objects::{JClass, JString};
use jni::EnvUnowned;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;

static OPEN: Mutex<Option<(Checker, Llm)>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);

pub struct Outcome {
    /// Milliseconds to open the model (0 when it was open), then for spelling
    /// and for grammar.
    pub times: [u128; 3],
    pub text: String,
}

pub fn supported() -> bool {
    #[cfg(target_arch = "aarch64")]
    return std::arch::is_aarch64_feature_detected!("dotprod")
        && std::arch::is_aarch64_feature_detected!("fp16");
    #[cfg(not(target_arch = "aarch64"))]
    true
}

pub fn correct(model: &Path, note: &str) -> Result<Outcome, String> {
    if note.chars().count() > correct::MAX_NOTE {
        return Err("too long".into());
    }
    if !supported() {
        return Err("processor".into());
    }
    STOP.store(false, Relaxed);
    DONE.store(0, Relaxed);
    TOTAL.store(0, Relaxed);
    let go_on = || !STOP.load(Relaxed);
    let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());

    let start = Instant::now();
    if open.is_none() {
        *open = Some((Checker::new("in"), Llm::load(model)?));
    }
    let (checker, llm) = open.as_mut().ok_or("model")?;
    let opened = start.elapsed().as_millis();

    let start = Instant::now();
    // Nothing is remembered between runs, so that each one is timed in full.
    let mut settled = Default::default();
    let spelt = correct::spelling(checker, llm, &mut settled, note, &[], go_on)?;
    let spelling = start.elapsed().as_millis();

    let start = Instant::now();
    let text = correct::grammar(llm, &spelt, |done, total| {
        DONE.store(done, Relaxed);
        TOTAL.store(total, Relaxed);
        go_on()
    })?;
    if !go_on() {
        return Err("stopped".into());
    }
    Ok(Outcome {
        times: [opened, spelling, start.elapsed().as_millis()],
        text,
    })
}

/// Gives "opened spelling grammar", a new line and the text, or "!" and what
/// went wrong.
#[no_mangle]
pub extern "system" fn Java_io_github_fluidfocuschannel_smartnote_trial_Engine_correct<'a>(
    mut env: EnvUnowned<'a>,
    _class: JClass<'a>,
    model: JString<'a>,
    note: JString<'a>,
) -> JString<'a> {
    env.with_env(|env| -> Result<_, Error> {
        let answer = match correct(Path::new(&model.to_string()), &note.to_string()) {
            Ok(Outcome {
                times: [o, s, g],
                text,
            }) => format!("{o} {s} {g}\n{text}"),
            Err(e) => format!("!{e}"),
        };
        JString::new(env, answer)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

/// Sentences done, times 65536, plus sentences in all.
#[no_mangle]
pub extern "system" fn Java_io_github_fluidfocuschannel_smartnote_trial_Engine_progress(
    _env: EnvUnowned,
    _class: JClass,
) -> i32 {
    (DONE.load(Relaxed) << 16 | TOTAL.load(Relaxed)) as i32
}

#[no_mangle]
pub extern "system" fn Java_io_github_fluidfocuschannel_smartnote_trial_Engine_stop(
    _env: EnvUnowned,
    _class: JClass,
) {
    STOP.store(true, Relaxed);
}
