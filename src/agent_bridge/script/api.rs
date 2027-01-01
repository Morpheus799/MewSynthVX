//! No project deserialization from JS. Even a direct __host call uses this allowlist.
mod panel;
use super::super::voices::{self, Singer, Voices};
use crate::{
    model::*,
    synthesis::runtime::Runtime,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, String>;
const MAX_POSITION: i64 = 100_000 * QUARTER;

#[derive(Deserialize)]
#[serde(
    tag = "method",
    content = "args",
    rename_all = "camelCase",
    deny_unknown_fields
)]
enum Op {
    Print((String,)),
    Context(),
    Tracks(),
    Voices(),
    Parameters(),
    Time(),
    SecondsAt((i64,)),
    PositionAt((f64,)),
    Tempo(i64, f64),
    Meter(i32, u32, u32),
    AddTrack((String,)),
    RenameTrack(usize, String),
    Mixer(usize, Extra),
    SetVoice(usize, String, String),
    Info(usize, usize),
    Capabilities(usize, usize),
    VoiceParameters(usize, usize),
    SetVoiceParameters(usize, usize, Extra),
    VocalModes(usize, usize),
    SetVocalModes(usize, usize, Option<PublicModeMap>),
    Notes(usize, usize),
    AddNote(usize, usize, Extra),
    UpdateNote(usize, usize, String, Extra),
    RemoveNote(usize, usize, String),
    Curve(usize, usize, String),
    Sample(usize, usize, String, i64),
    SetCurve(usize, usize, String, Vec<(i64, f64)>, String),
    ReplaceCurveRange(usize, usize, String, i64, i64, Vec<(i64,f64)>),
    AddPoint(usize, usize, String, i64, f64),
    ClearRange(usize, usize, String, i64, i64),
}

pub(super) struct State {
    pub baseline: Option<std::sync::Arc<Project>>,
    pub resources:Option<crate::synthesis::runtime::VoiceLibrary>,
    pub project: Project,
    pub progress: super::super::activity::Progress,
    pub context: Value,
    pub output: Vec<String>,
    pub failure_details: Value,
    pub touched: BTreeSet<(usize, usize)>,
    timing: BTreeSet<(usize, usize)>,
    voices: Voices,
    written_modes: BTreeSet<(usize, usize, String)>,
    panel_tracks: BTreeSet<usize>,
    printed: usize,
    traffic: usize,
    calls: usize,
}

fn check(ok: bool, msg: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(msg.into()) }
}
fn text(s: &str, limit: usize) -> Result<()> {
    check(
        !s.chars().any(char::is_control) && s.chars().count() <= limit,
        "Invalid text or text too long",
    )
}
fn time(position: i64) -> Result<()> {
    check(
        (0..=MAX_POSITION).contains(&position),
        "Time outside project limits",
    )
}
fn number(value: &Value, min: f64, max: f64) -> bool {
    value.as_f64().is_some_and(|v| (min..=max).contains(&v))
}
fn attribute(k: &str, v: &Value) -> bool {
    match k {
        "muted" | "evenSyllableDuration" => v.is_boolean(),
        "expValueX" | "expValueY" => number(v, -1., 1.),
        "dF0VbrMod" | "cTimeDispersion" | "cPhraseTailDispersion" | "cPitchDispersion" => {
            number(v, 0., 2.)
        }
        "rTone" => number(v, -5., 1.),
        "rIntonation" => number(v, -0.75, 0.75),
        "dur" | "strength" => v
            .as_array()
            .is_some_and(|a| a.len() <= 128 && a.iter().all(|x| number(x, 0., 4.))),
        "phonemes" => v.as_array().is_some_and(|rows| {
            rows.len() <= 128
                && rows.iter().all(|row| {
                    row.as_object().is_some_and(|r| {
                        r.iter().all(|(key, val)| match key.as_str() {
                            "leftOffset" | "strength" | "activity" | "position" => {
                                number(val, -1., 1.)
                            }
                            _ => false,
                        })
                    })
                })
        }),
        _ => crate::synthesis::sv1_defaults::lookup(k)
            .is_some_and(|c| v.as_f64().is_some_and(|x| c.contains(x))),
    }
}
fn patch(n: &mut Note, mut fields: Extra) -> Result<()> {
    if let Some(v) = fields.remove("lyrics") {
        let s = v.as_str().ok_or("Expected lyrics text")?;
        text(s, 256)?;
        if n.lyrics != s {
            n.lyrics = s.into();
            n.phonemes.clear();
            n.attributes.remove("phonemes");
            n.extra.remove("rynthvLegacyPhonemes");
        }
    }
    if let Some(value) = fields.remove("language") {
        let s = value.as_str().ok_or("Expected language")?;
        let previous = n.attributes.remove("languageOverride");
        let alphabet = n.attributes.remove("phoneset");
        let dictionary = n.attributes.remove("advancedDictionary");
        if !s.is_empty() {
            let lang = Language::parse(s).ok_or("Unknown language")?;
            n.attributes
                .insert("languageOverride".into(), lang.id().into());
        }
        if previous.as_ref() != n.attributes.get("languageOverride")
            || alphabet.is_some()
            || dictionary.is_some()
        {
            n.phonemes.clear();
            n.attributes.remove("phonemes");
            n.extra.remove("rynthvLegacyPhonemes");
        }
    }
    if let Some(v) = fields.remove("phonemes") {
        let s = v.as_str().ok_or("Expected phonemes text")?;
        text(s, 1024)?;
        if n.phonemes != s {
            n.phonemes = s.into();
            n.attributes.remove("phonemes");
            n.extra.remove("rynthvLegacyPhonemes");
        }
    }
    for (key, value) in fields {
        match key.as_str() {
            "pitch" => {
                n.pitch = value
                    .as_u64()
                    .filter(|&p| p <= 127)
                    .ok_or("Expected MIDI pitch 0..127")? as i32
            }
            "onset" => n.onset = value.as_i64().ok_or("Expected integer onset")?,
            "duration" => n.duration = value.as_i64().ok_or("Expected integer duration")?,
            "mode" => {
                n.musical_type = NoteMode::parse(value.as_str().ok_or("Expected mode")?)?
                    .id()
                    .into()
            }
            "attributes" => {
                for (k, v) in value.as_object().ok_or("Expected attributes object")? {
                    if !attribute(k, v) {
                        return Err(format!("Invalid note attribute: {k}"));
                    }
                    n.attributes.insert(k.clone(), v.clone());
                }
            }
            _ => return Err(format!("Unsupported note field: {key}")),
        }
    }
    time(n.onset)?;
    check(
        n.duration > 0 && n.duration <= MAX_POSITION - n.onset,
        "Invalid duration",
    )?;
    Ok(())
}
pub(in crate::agent_bridge) fn parameter(key: String) -> Result<Parameter> {
    if let Some(name) = key.strip_prefix("vocalMode_") {
        text(name, 128)?;
        check(!name.trim().is_empty(), "Missing vocal mode name")?;
        return Ok(Parameter::VocalMode(key));
    }
    Parameter::ALL
        .into_iter()
        .find(|p| p.key() == key)
        .ok_or_else(|| format!("Unknown parameter: {key}"))
}
fn point((lo,hi): (f64,f64), (x, y): (i64, f64)) -> Result<()> {
    time(x)?;
    check((lo..=hi).contains(&y), "Point outside parameter range")
}

impl State {
    pub fn new(project: Project, context: Value, s: &Runtime) -> Self {
        Self {
            project,
            baseline:None,
            resources:None,
            context,
            voices: Voices::new(s),
            written_modes: Default::default(),
            panel_tracks: Default::default(),
            output: vec![],
            failure_details: json!({}),
            progress: Default::default(),
            touched: BTreeSet::new(),
            timing: BTreeSet::new(),
            printed: 0,
            traffic: 0,
            calls: 0,
        }
    }
    fn track(&self, t: usize) -> Result<&Track> {
        let track = self
            .project
            .tracks
            .get(t.checked_sub(1).ok_or("Invalid track index")?)
            .ok_or("Invalid track index")?;
        check(
            !track.is_instrument() && !track.is_instrumental(),
            "Vocal track required",
        )?;
        Ok(track)
    }
    fn reference(&self, t: usize, g: usize) -> Result<&GroupRef> {
        let track = self.track(t)?;
        match g {
            1 => Ok(&track.main_ref),
            _ => track
                .groups
                .get(g.checked_sub(2).ok_or("Invalid group index")?)
                .ok_or("Invalid group index".into()),
        }
    }
    fn group(&self, t: usize, g: usize) -> Result<&Group> {
        self.project
            .group(&self.reference(t, g)?.group_id)
            .ok_or("Missing group".into())
    }
    fn singer(&self, t:usize, g:usize) -> Result<&Singer> {
        self.voices.resolve(self.track(t)?,self.reference(t,g)?)
            .ok_or_else(|| "Select an installed singer for this group first".into())
    }
    fn curve_range(&self,t:usize,g:usize,p:&Parameter) -> (f64,f64) {
        voices::curve_range(p,self.singer(t,g).ok(),self.voices.settings)
    }
    fn check_mode_write(&mut self,t:usize,g:usize,name:&str) -> Result<()> {
        let singer=self.singer(t,g)?;
        if let Err(err)=singer.check_mode(name) {
            self.failure_details=json!({"key":name,"availableModes":singer.vocal_modes.iter().take(128).map(|s|s.chars().take(128).collect::<String>()).collect::<Vec<_>>()});
            return Err(err);
        }
        self.written_modes.insert((t,g,name.to_owned()));
        Ok(())
    }
    fn edit(&mut self, t: usize, g: usize) -> Result<&mut Group> {
        let id = self.reference(t, g)?.group_id.clone();
        if self.touched.insert((t, g)) {
            check(self.touched.len() <= 128, "Too many edited groups")?;
            check(
                self.project
                    .tracks
                    .iter()
                    .flat_map(Track::references)
                    .filter(|r| r.group_id == id)
                    .count()
                    == 1,
                "Shared group: unlink it first",
            )?;
        }
        self.project.group_mut(&id).ok_or("Missing group".into())
    }
    pub fn validate(&mut self) -> Result<()> {
        // setVoice can run after a curve edit in the same transaction.
        for (t,g,name) in &self.written_modes {
            self.singer(*t,*g)?.check_mode(name)?;
        }
        for &(t, g) in &self.timing {
            let r = self.reference(t, g)?.clone();
            let group = self.project.group_mut(&r.group_id).ok_or("Missing group")?;
            group.notes.sort_by_key(|n| n.onset);
            let mut end = None;
            for n in &group.notes {
                let start = n.onset.checked_add(r.blick_offset).ok_or("Time overflow")?;
                let next = start.checked_add(n.duration).ok_or("Time overflow")?;
                check(
                    start >= r.blick_absolute_begin && next <= r.visible_end(),
                    "Note outside group boundaries",
                )?;
                check(
                    end.is_none_or(|e| start >= e),
                    "Overlapping notes: use separate vocal tracks",
                )?;
                end = Some(next);
            }
        }
        crate::storage::validate(&self.project)
    }

    pub fn request(&mut self, input: &str) -> Result<String> {
        self.calls += 1;
        self.traffic += input.len();
        check(
            self.calls <= 100_000
                && input.len() <= 4 * 1024 * 1024
                && self.traffic <= 32 * 1024 * 1024,
            "Script operation budget exceeded",
        )?;
        let op: Op =
            serde_json::from_str(input).map_err(|e| format!("Invalid script call: {e}"))?;
        let value = self.apply(op)?;
        let result = json!({"value":value}).to_string();
        self.traffic += result.len();
        check(
            self.traffic <= 32 * 1024 * 1024,
            "Script result budget exceeded",
        )?;
        Ok(result)
    }

    fn apply(&mut self, op: Op) -> Result<Value> {
        use Op::*;
        match op {
            Print((s,))=>{
                self.printed+=s.len()+1;
                check(self.printed<=16*1024 && self.output.len()<512,"Print limit exceeded")?;
                self.output.push(s);
            }
            Context()=>return Ok(self.context.clone()),
            Voices()=>return Ok(json!(self.voices.entries)),
            Parameters()=>return Ok(voices::parameters(None,self.voices.settings)),
            Capabilities(t,g)=>return Ok(self.singer(t,g)?.capabilities(self.voices.settings)),
            VoiceParameters(t,g)=>return self.panel_parameters(t,g),
            VocalModes(t,g)=>return self.panel_modes(t,g),
            SetVoiceParameters(t,g,patch)=>self.set_panel_parameters(t,g,patch)?,
            SetVocalModes(t,g,patch)=>self.set_panel_modes(t,g,patch)?,
            Tracks()=>return Ok(json!(self.project.tracks.iter().enumerate().map(|(i,t)|json!({
                "trackIndex":i+1,"name":t.name,"groupCount":1+t.groups.len(),
                "kind":if t.is_instrument(){"instrument"}else if t.is_instrumental(){"audio"}else{"voice"},
                "gainDecibel":t.mixer.get("gainDecibel"),"pan":t.mixer.get("pan"),"mute":t.mixer.get("mute"),"solo":t.mixer.get("solo")
            })).collect::<Vec<_>>())),
            Time()=>return Ok(json!({"tempo":self.project.time.tempo.iter().map(|x|(x.position,x.bpm)).collect::<Vec<_>>(),
                "meter":self.project.time.meter.iter().map(|x|(x.index,x.numerator,x.denominator)).collect::<Vec<_>>()})),
            SecondsAt((x,))=>{time(x)?;return Ok(json!(self.project.time.seconds_at(x)))},
            PositionAt((s,))=>{check((0.0..=86400.).contains(&s),"Invalid seconds")?;return Ok(json!(self.project.time.position_at(s)))},
            Tempo(x,bpm)=>{
                time(x)?;check((10.0..=1000.0).contains(&bpm),"Invalid BPM")?;
                let marks=&mut self.project.time.tempo;
                match marks.binary_search_by_key(&x,|v|v.position){
                    Ok(i)=>marks[i].bpm=bpm,
                    Err(i)=>marks.insert(i,crate::model::Tempo{position:x,bpm,extra:Extra::new()}),
                }
            }
            Meter(index,numerator,denominator)=>{
                check((0..=100000).contains(&index)&&(1..=64).contains(&numerator)&&denominator.is_power_of_two()&&denominator<=64,"Invalid meter")?;
                let marks=&mut self.project.time.meter;
                match marks.binary_search_by_key(&index,|v|v.index){
                    Ok(i)=>{marks[i].numerator=numerator;marks[i].denominator=denominator},
                    Err(i)=>marks.insert(i,crate::model::Meter{index,numerator,denominator,extra:Extra::new()}),
                }
            }
            AddTrack((name,))=>{
                text(&name,128)?;
                check(!name.trim().is_empty()&&self.project.tracks.len()<256,"Invalid name or too many tracks")?;
                let mut track=Track::new(self.project.tracks.len());
                track.name=name;
                track.disp_color=self.project.next_track_color();
                self.project.tracks.push(track);
                return Ok(json!(self.project.tracks.len()))
            }
            RenameTrack(t,name)=>{
                self.track(t)?;text(&name,128)?;check(!name.trim().is_empty(),"Missing name")?;
                self.project.tracks[t-1].name=name;
            }
            Mixer(t,patch)=>{
                self.track(t)?;
                for (k,v) in patch{
                    check(match k.as_str(){
                        "mute"|"solo"=>v.is_boolean(),
                        "gainDecibel"=>number(&v,-48.,12.),
                        "pan"=>number(&v,-1.,1.),
                        _=>false,
                    },"Unsupported mixer field or value")?;
                    let v=v.as_f64().map(Value::from).unwrap_or(v);
                    self.project.tracks[t-1].mixer.insert(k,v);
                }
            }
            SetVoice(t,id,rev)=>{
                self.track(t)?;
                check(!self.panel_tracks.contains(&t),"Select a singer before editing its voice controls")?;
                let singer=self.voices.entries.iter().find(|v|v.database_id==id && v.revision.to_string()==rev).ok_or("Voice or revision unavailable")?;
                let track=&mut self.project.tracks[t-1];
                for r in std::iter::once(&mut track.main_ref).chain(&mut track.groups){
                    crate::editor::write_singer(&mut r.database,Some((&id,&singer.name,singer.revision,singer.family)));
                }
            }
            Info(t,g)=>{
                let r=self.reference(t,g)?;
                let group=self.group(t,g)?;
                return Ok(json!({"name":group.name,"noteCount":group.notes.len(),"begin":r.blick_absolute_begin,"end":r.blick_absolute_end,
                    "offset":r.blick_offset,"pitchOffset":r.pitch_offset,"databaseId":r.database.get("id"),"revision":r.database.get("version"),
                    "shared":self.project.tracks.iter().flat_map(Track::references).filter(|x|x.group_id==r.group_id).count()>1,
                    "voiceParameters":self.panel_parameters(t,g)?,"vocalModes":self.panel_modes(t,g)?}))
            }
            Notes(t,g)=>return Ok(json!(self.group(t,g)?.notes.iter().map(|n|json!({
                "id":n.id.to_string(),"onset":n.onset,"duration":n.duration,"pitch":n.pitch,
                "lyrics":n.lyrics,"phonemes":n.phonemes,"mode":n.musical_type,"attributes":n.attributes
            })).collect::<Vec<_>>())),
            AddNote(t,g,fields)=>{
                check(["onset","duration","pitch"].iter().all(|k|fields.contains_key(*k)),"Need onset, duration, pitch")?;
                let mut n=Note::new(0,0,0);
                patch(&mut n,fields)?;
                let id=n.id.to_string();
                self.timing.insert((t,g));
                let reference=self.reference(t,g)?;
                self.progress.update(|v|v.note(t,reference,&n));
                self.edit(t,g)?.notes.push(n);
                return Ok(json!(id))
            }
            UpdateNote(t,g,id,fields)=>{
                if fields.contains_key("onset")||fields.contains_key("duration"){self.timing.insert((t,g));}
                let id=id.parse::<u64>().map_err(|_|"Invalid note id")?;
                let offset=self.reference(t,g)?.blick_offset;
                let n=self.edit(t,g)?.notes.iter_mut().find(|n|n.id==id).ok_or("Missing note")?;
                let prev=n.onset.saturating_add(offset);
                let prev_end=prev.saturating_add(n.duration);
                patch(n,fields)?;
                let start=n.onset.saturating_add(offset);
                let end=start.saturating_add(n.duration);
                self.progress.update(|v|{v.mark(t,prev,prev_end);v.mark(t,start,end)});
            }
            RemoveNote(t,g,id)=>{
                let id=id.parse::<u64>().map_err(|_|"Invalid note id")?;
                let notes=&mut self.edit(t,g)?.notes;
                let i=notes.iter().position(|n|n.id==id).ok_or("Missing note")?;
                let n=notes.remove(i);
                let r=self.reference(t,g)?;
                self.progress.update(|v|v.note(t,r,&n));
            }
            Curve(t,g,key)=>{
                let p=parameter(key)?;
                let empty=Automation::default();
                let a=self.group(t,g)?.automation(&p).unwrap_or(&empty);
                return Ok(json!({"mode":a.mode,"points":a.points,"range":self.curve_range(t,g,&p),"default":p.default_value()}))
            }
            Sample(t,g,key,x)=>{
                time(x)?;
                let p=parameter(key)?;
                let d=p.default_value() as f32;
                return Ok(json!(self.group(t,g)?.automation(&p).map_or(d,|a|a.sample(x,d))))
            }
            SetCurve(t,g,key,points,mode)=>{
                let p=parameter(key)?;
                if matches!(p,Parameter::VocalMode(_)) && !points.is_empty() {
                    self.check_mode_write(t,g,p.label())?;
                }
                let range=self.curve_range(t,g,&p);
                for &pt in &points {point(range,pt)?;}
                let r=self.reference(t,g)?;
                let old=self.group(t,g)?.automation(&p).map(|a|a.points.as_slice()).unwrap_or_default();
                self.progress.update(|v|v.curve(t,r,old,&points));
                let a=self.edit(t,g)?.automation_mut(&p);
                a.points=points;a.mode=mode;
                a.validate()?;
            }
            ReplaceCurveRange(t,g,key,first,end,points)=>{
                time(first)?;time(end)?;
                check(first<end,"Expected first < endExclusive")?;
                let p=parameter(key)?;
                let range=self.curve_range(t,g,&p);
                let mut prior=None;
                for &pt in &points {
                    point(range,pt)?;
                    check((first..end).contains(&pt.0) && prior.is_none_or(|x|x<pt.0),
                        "Points must increase strictly inside [first, endExclusive)")?;
                    prior=Some(pt.0);
                }
                if matches!(p,Parameter::VocalMode(_)) && !points.is_empty() {
                    self.check_mode_write(t,g,p.label())?;
                }
                let old=self.group(t,g)?.automation(&p).map_or(&[][..],|a|a.points.as_slice());
                let lo=old.partition_point(|pt|pt.0<first);
                let hi=old.partition_point(|pt|pt.0<end);
                if old[lo..hi]==points {return Ok(Value::Null);}
                let r=self.reference(t,g)?;
                self.progress.update(|v|v.local(t,r,first,end-1));
                let a=self.edit(t,g)?.automation_mut(&p);
                a.points.splice(lo..hi,points);
                a.validate()?;
            }
            AddPoint(t,g,key,x,y)=>{
                let p=parameter(key)?;
                if matches!(p,Parameter::VocalMode(_)) {self.check_mode_write(t,g,p.label())?;}
                point(self.curve_range(t,g,&p),(x,y))?;
                let r=self.reference(t,g)?;
                self.progress.update(|v|v.local(t,r,x,x));
                self.edit(t,g)?.automation_mut(&p).insert(x,y);
            }
            ClearRange(t,g,key,x,y)=>{
                time(x)?;time(y)?;check(x<=y,"Invalid range")?;
                let p=parameter(key)?;
                if self.group(t,g)?.automation(&p).is_some(){
                    let r=self.reference(t,g)?;
                    self.progress.update(|v|v.local(t,r,x,y));
                    self.edit(t,g)?.automation_mut(&p).points.retain(|(at,_)|!(x..=y).contains(at));
                }
            }
        }
        Ok(Value::Null)
    }
}
