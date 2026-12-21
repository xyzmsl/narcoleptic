use std::sync::{Arc, Mutex};

use swc_common::{
    GLOBALS, SourceMap,
    errors::{DiagnosticBuilder, Emitter, Handler},
    sync::Lrc,
};
use swc_ts_fast_strip::{Mode, Options, operate};

use crate::problem::{Problem, problem};

#[derive(Clone)]
struct Mistakes {
    file: String,
    map: Lrc<SourceMap>,
    found: Arc<Mutex<Option<String>>>,
}

impl Emitter for Mistakes {
    fn emit(&mut self, mistake: &mut DiagnosticBuilder<'_>) {
        let Ok(mut found) = self.found.lock() else {
            return;
        };
        if found.is_some() {
            return;
        }
        let place = mistake.span.primary_span();
        let line = place.map_or(1, |span| self.map.lookup_char_pos(span.lo).line);
        let text = mistake.message().replace(" in strip-only mode", "");
        *found = Some(format!("{}:{line}: {text}", self.file));
    }
}

pub fn strip(file: &str, text: String) -> Result<String, Problem> {
    let map: Lrc<SourceMap> = Lrc::default();
    let mistakes = Mistakes {
        file: file.to_owned(),
        map: map.clone(),
        found: Arc::default(),
    };
    let handler = Handler::with_emitter(true, false, Box::new(mistakes.clone()));
    let options = Options {
        module: Some(true),
        filename: None,
        parser: Default::default(),
        mode: Mode::StripOnly,
        transform: None,
        deprecated_ts_module_as_error: None,
        source_map: false,
    };
    let result = GLOBALS.set(&Default::default(), || {
        operate(&map, &handler, text, options)
    });
    result.map(|output| output.code).map_err(|error| {
        let found = mistakes.found.lock().ok().and_then(|found| found.clone());
        problem(found.unwrap_or_else(|| format!("{file}: {}", error.message)))
    })
}
