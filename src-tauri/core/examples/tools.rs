//! Prints the instructions and the tools the way a model gets them: cargo run -p joki-core --example tools
fn main() {
    use joki_core::*;
    let mut s = Settings::default();
    s.brain.options.entry("anthropic".into()).or_default().model = "claude-sonnet-5-6".into();
    let e = s.engine(Part::Brain, "anthropic").unwrap();
    let (obs, desk) = (Observation::default(), Desk::default());
    let p = Prompt {
        goal: "", added: &[], earlier: &[], history: &[], desk: &desk, learned: &[], about: &[], obs: &obs,
        sensitive: false, hard: false, place: Place::default(), news: &[], frame: Frame::default(),
    };
    if let Body::Json(v) = brain_request(&e, None, &p).body {
        println!("{v}");
    }
}
