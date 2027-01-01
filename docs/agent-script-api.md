# MewSynthVX external scripting API

Run MewSynthVX.Cli.exe on Windows or mewsynthvx-cli beside the editor on other platforms.
Use --json before a command for compact JSON. Read ping, project list, project status, editor selection,
voice list and voice parameters first. Use capabilities for the live query schemas.

## Choosing a project

- `list_projects` returns projects in tab order, their per-open `projectId`, revision, name,
  dirty flag and track count. `activeProjectId` tracks the visible editor. The MCP connection's
  `selectedProjectId` is independent of the GUI.
- With several open projects, use `select_project` with `{"projectId":"<ID>"}` before editing.
  Pass `projectId` on any project tool to override the binding for just that call.
  An unqualified `get_project` on a single project binds that MCP connection automatically.
- CLI commands are stateless. Use `project list`, then `--project ID project status` or
  `--project ID script run --file edits.js --dry-run`. Put `--json` first if needed.
  File bridge clients send projectId at the top level of project requests alongside args.
- A background project may need time to resume synthesis. Never assume its playhead follows
  the visible one. PROJECT_REQUIRED means the target is ambiguous. PROJECT_NOT_FOUND means
  the ID is invalid or closed. Ask the user which target to use if names are ambiguous.
  Reopening the same file assigns a fresh ID. Always recheck revision after a tab closes.

## MCP

Use Settings → Experimental → Automation → MCP configuration → Copy configuration.
Clients can also launch the CLI directly with the single argument `mcp` over stdio.
No port, working directory, credentials or separate server install is needed.

1. Call `ping` and `list_projects`, choose the intended target, then call `get_project` and `get_editor_context`. Check the open project and permission.
2. Inspect the exact target. Re-read it before writing to detect manual changes. Preserve
   those changes. Selection, viewport and playhead are under user control.
3. For scripts call `preview_script` with `{"code":"print(mew.tracks())"}` or the intended code.
   To apply, send `run_script` with the returned `revision` as `expectedRevision` and
   exactly one of `previewToken` from the result or the same deterministic `code`.
   Other write tools also need the opaque `target` from the specified query.
4. Acknowledge the actual result. On rejection, timeout or conflict stop and inspect again.
   The editor may wait for approval. Allow at least 60 seconds for the client timeout.

The overview bar and rulers indicate script activity. Blue means preview, purple means editing,
amber means waiting for approval and green means applied. The status bar lists track and bar
numbers. Nearby spans are merged. The summary's `ranges` are approximate absolute blick pairs.
Pure queries never select notes or scroll the viewport. File-based MIDI import is CLI-only.

### Reusing a preview

An edit preview can return previewToken, baseRevision and expiresInMs (normally 300000).
It refers to the exact candidate, including generated IDs. Keep it private. It is bound to
the editor session, project, revision and editing context, including selection and playhead.
An unchanged project may have no token. A bounded in-memory cache may evict older previews.
Check previewUnavailable before using the source fallback.

Use the token for any authorized auditions before applying. Application consumes the token
once admitted, including a rejected or cancelled approval. A pre-admission BUSY leaves it
available. Application still requires write permission and the usual revision and approval.
On PREVIEW_UNAVAILABLE or STALE_REVISION inspect current state and make a new preview.
On uncertain outcomes read back the project before any further write.

For CLIENT_ERROR check missingKeys, unknownKeys and invalidKeys. A host operation failure
aborts the whole script even if caught by JS. SCRIPT_ERROR can include outputBeforeError,
operation, key, availableModes and applied=false. Cancellation and expiry suppress output.

## Audio clips

The user must enable **Allow agents to access audio clips** in Settings → Experimental → Automation.
This separate permission also applies in read-only mode. Check `ping` for `audioEnabled`. Only request passages authorized by the user. Never send audio to another
service without their permission.

Use `render_audio_range` with one time coordinate pair. Examples of arguments

~~~json
{"mode":"vocal","trackIndex":1,"startBar":17,"endBar":25,"paddingMs":500,"waitMs":15000,"delivery":"file"}
~~~

~~~json
{"mode":"mix","startSeconds":12.5,"endSeconds":17,"delivery":"audio"}
~~~

- Bars start at 1. End is exclusive, so 17 to 25 covers bars 17 through 24. Seconds are absolute.
  Optional paddingMs is 0..5000 on each side (default 0), clipped at time zero.
  There is no duration cap. Prefer file delivery for long passages. An inline reply is a single
  MCP message and clients may impose their own size or timeout limits.
- Specify a 1-based trackIndex for vocal, dry (vocal before track effects and voice morphing),
  or instrument (virtual instrument). Omit it for mix, which includes backing and recorded tracks.
  Mute, solo, gain and pan remain effective. Provide the optional revision from get_project to pin the edit.
- The default file delivery gives a temporary WAV path for local tools. MCP delivery audio
  adds an audio/wav content block instead of a path. Both use 48 kHz, 16-bit stereo PCM.
  Format is always wav. For the CLI use query render_audio_range with file delivery.
- Results include revision, audioId, cached, startSeconds, endSeconds, duration and frames.
  waitMs accepts 0..30000 and defaults to 0. It only bounds waiting for synthesis.
  effectiveWaitMs reserves five seconds of remaining bridge time. Check waitedMs and
  error.range on AUDIO_PENDING. A committed edit during the wait invalidates the request.
  The target range can be ready while other tracks are busy.
  Top-level peakDbfs, rmsDbfs and channelRmsDbfs [left, right] describe delivered PCM16,
  including padding. Silence gives null dB. preClipPeakDbfs and clipSamples measure the
  float mix before quantization, counting individual channel samples with abs(value)>1.
  With padding, rangeStats repeats these fields for the exact requested interval.
  These are sample levels, not LUFS or true peak.
  Reuse the same arguments to request another delivery. Keep old file paths for short-lived A/B
  comparisons within a session. Cache files are private, session-scoped and subject to eviction
  (512 MiB or 256 clips). A new clip larger than this budget is kept on its own. Large WAVs
  use RF64 when the RIFF size cannot fit in 32 bits. Permission changes clear the session.
  No output path is accepted.
- AUDIO_PENDING means the requested audio is not ready. Check synthesis status and retry
  only when ready. NO_AUDIO means no audible sources overlap. Check tracks on AUDIO_FAILED.
  A stale revision requires reading the project again. Temporary audio does not affect playback or undo.

### Audition edits without applying

Use preview_render_audio_range with the same audio permission, a single singer track,
mode dry or vocal, and exactly one of previewToken or code. Times refer to the candidate.
Default waitMs is 30000. Example using the token from preview_script

~~~json
{"previewToken":"<token>","mode":"dry","trackIndex":1,"startBar":9,"endBar":13,"paddingMs":200}
~~~

The isolated render keeps full phrases. fullTrackContext indicates extra history for
stateful processing. previewId identifies the trial output, baseRevision the original.
Compare identical windows across candidates, then apply only the chosen token.
One isolation job runs at a time. No playback, tab switch or undo step occurs.

## CLI workflow

- Open the intended project and enable Settings → Experimental → Automation. Close Settings.
- Use script run --file edits.js --dry-run to inspect output, summary and revision.
  Alternatives are --stdin and --code JS. Dry runs work in read-only mode.
- Apply the cached candidate using script run --preview-token TOKEN --revision REV.
  Alternatively, apply the same file with script run --file edits.js --revision REV.
  File and code submissions run the script again. Tokens reuse the previewed result.
  Keep scripts deterministic. Omit --dry-run only for
  authorized edits. Ask mode waits for the user in the editor, up to 55 seconds including execution.
  Approval applies the exact candidate shown for that submission without another execution.
- A successful edit creates one undo step. A failed script discards every edit. On timeout or
  conflict check current state. Never auto-retry rejected or uncertain edits.
- For existing MIDI use midi import --file FILE --dry-run. This appends one voice track per
  nonempty MIDI track. --with-time also inserts or updates tempo and meter marks at matching
  positions. Use monophonic tracks. The CLI parses the file locally.
- Scripts have no playback, save, export, clipboard, network or filesystem commands.
  The user handles listening, saving and export. Never print host.json or credentials.

## JavaScript

Synchronous function body, no main function. Use print(value, ...) to collect output.
1-based track and group indices, main group 1. Meter bars start at 0. All times are integer
blicks unless labeled seconds. Group note/curve times are local, project tempo is absolute.
Convert via mew.ticks(beats), mew.quarter, mew.secondsAt(position), mew.positionAt(seconds).
Objects returned by queries are snapshots. Only the operations below mutate the working copy.

- mew.context() returns trackIndex, groupIndex, selectedTracks, selectedNoteIds (up to 4096),
  selectedNoteCount, playhead, playing and quarter. mew.tracks() lists track names and mixer state.
- mew.time() returns tempo and meter arrays. mew.tempo(position,bpm) and
  mew.meter(bar,numerator,denominator) upsert marks. BPM 10..1000.
- mew.addTrack(name) returns a new vocal track index. mew.renameTrack(track,name).
  mew.mixer(track,{gainDecibel,pan,mute,solo}) accepts a partial patch. Gain −48..12 dB, pan −1..1.
- mew.voices() lists available singers. mew.setVoice(track,databaseId,revision) uses the exact
  strings from one entry and sets all references on that track. Check vocalModes before use.
  Each entry includes family, defaultLanguage, languages, vocalModes and hiddenVocalModes.
  Use defaultLanguage even when the first language differs. When modeCatalogueComplete is
  false, loading the singer may reveal more modes. Filter large lists before printing.
- const g = mew.group(track, group = 1). Use g.info() for offset, boundaries, singer and
  sharing. Shared content must be unlinked in the editor before editing.
- g.capabilities() resolves the singer for this reference, including inherited settings.
  Inspect voice, parameters, vocalModeRange and vocalModeOffsetRange before editing.
  The MCP get_parameters query accepts trackIndex and optional groupIndex (default 1).
  Check supported and reason for each curve. Only Sv2 uses mouthOpening.
- The MCP get_voice_controls query accepts trackIndex and groupIndex and returns
  the resolved voice, voiceParameters and vocalModes. g.info() also includes
  voiceParameters and vocalModes. Read g.voiceParameters() and
  g.vocalModes() before adding offsets. Both return stored, effective and source.
  Effective values include track inheritance before curves and DSP shaping.
  g.vocalModes() also returns inherited. Mode values have pitch, timbre and
  pronunciation components. Missing components contribute zero.
- g.setVoiceParameters({paramLoudness:-2,paramTension:0.15}) patches static controls.
  Other keys are paramGender, paramBreathiness and paramToneShift. Pass null for a
  field to remove the local override. Check g.capabilities().voiceParameters for
  units, supported controls and limits. Group 1 holds the track defaults.
- g.setVocalModes({Power:60,Airy:20}) sets all three components in percent.
  Sv2 also accepts partial component patches such as {Power:{timbre:55}}.
  Use 0 to reset a mode. Editing an inherited group first copies track modes,
  preserving unrelated modes. g.setVocalModes(null) restores inheritance on a
  non-main group. Select the singer before changing its controls in a script.
  Preview changes with a dry run and check the voiceControls entries in the summary.
- For SV1, g.vocalModes() and get_voice_controls expose sv1StaticShaping with
  separate timbre, pitch and pronunciation entries. Each reports inputPercent,
  scale, weightsPercent and usedByNativeSv1. Native SV1 uses timbre. The other
  two are diagnostic projections for imported projects with differing controls.
  Each component is shaped independently across modes. The calculation floors negative weights, softens above 145%,
  then divides by max(1, sum(min(weight, 1))) in normalized units. Power 100 and Airy 50
  become about 66.67 and 33.33. A single 120 stays 120. Curves are added before per-frame
  shaping, so static percentages cannot predict every frame or its loudness.
- g.notes() returns notes with stable string id, onset, duration, pitch, lyrics, phonemes, mode
  and attributes. g.addNote({onset,duration,pitch,lyrics}) returns an id. Lyrics default to la.
  g.updateNote(id,patch) and g.removeNote(id) use that string. Re-read IDs after applying edits.
  Pitch 0..127, duration positive, onset nonnegative. Timing edits must finish within group
  boundaries with no overlapping notes. Use separate tracks for harmony.
- Optional note fields include language (e.g. mandarin, japanese, english, empty for inherited),
  phonemes (space-separated), mode (singing or rap), attributes. Changing lyrics clears manual
  pronunciation and phone rows before explicit overrides. Attributes merge by key.
  Supported attributes include muted and evenSyllableDuration booleans, expValueX/Y (−1..1),
  dF0VbrMod and cTimeDispersion/cPhraseTailDispersion/cPitchDispersion (0..2), rTone (−5..1),
  rIntonation (−0.75..0.75), manual pitch transition tF0Offset, tF0Left/Right and dF0Left/Right,
  vibrato tF0VbrStart, tF0VbrLeft/Right, dF0Vbr, fF0Vbr, pF0Vbr and dF0Jitter (editor ranges,
  depending on voice and note mode), dur and strength arrays (0..4), phonemes as an array of objects
  with optional leftOffset, strength, activity and position (−1..1). Phone arrays replace whole arrays.
- mew.parameters() lists standard keys, defaults and ranges. pitchDelta is in cents. Other keys
  include vibratoEnv, loudness, tension, breathiness, voicing, gender, toneShift, mouthOpening,
  rapIntonation and vocalMode_NAME. Use the rIntonation note attribute for rap.
  g.curve(key) returns {mode,points,range,default}.
  g.sample(key,position) interpolates. g.addPoint(key,position,value) inserts or updates.
  g.clearRange(key,start,end) removes points inclusively. g.setCurve(key,[[position,value],...],mode)
  replaces the entire curve, positions strictly increasing. Modes are cubic (default), cosine, linear.
- Use the exact mode name, e.g. vocalMode_Power. A curve adds percentage points to
  the static setting. A base of 100 with an offset of −40 yields 60 before shaping.
  Offsets span ±150 (±300 with extended styles). Unknown modes can be inspected and
  cleared. New points require a mode listed for the resolved singer.

Example for inspecting a selection and changing vibrato on selected notes only

~~~js
const c = mew.context();
if (!c.groupIndex || c.selectedNoteIds.length !== c.selectedNoteCount) throw Error("Check selection");
const group = mew.group(c.trackIndex, c.groupIndex);
const selected = new Set(c.selectedNoteIds);
for (const n of group.notes()) {
    if (!selected.has(n.id)) continue;
    print(n.id, n.lyrics, n.attributes.dF0VbrMod);
    group.updateNote(n.id, {attributes: {dF0VbrMod: 0.85}});
}
~~~

## Local curve windows

Query get_curve with trackIndex, groupIndex, key, and optionally startBar/endBar or
startSeconds/endSeconds. Filter bounds are absolute, end exclusive. Results contain
group-local [blick,value] points, offset, mode, default and range. Explicit windows return
first and endExclusive plus boundaryValues for a nonempty window. Values are sampled on
the complete curve, even if there are no points inside. includeNeighbors adds up to two
points on either side in leadingNeighbors and trailingNeighbors outside pagination.
Use 1-based start, limit (default 512, max 4096), and follow nextStart until null.
Pin revision across pages. Do not use a partial page as a complete replacement.

Use g.replaceCurveRange(key,first,endExclusive,points) for a single atomic edit in local
blicks. Supply strictly increasing points inside the half-open interval. An empty array
removes those points. The point at endExclusive and all other outside points survive.
Interpolation can affect adjacent segments. g.clearRange retains its inclusive end.

## Verify synthesis

get_synthesis_status includes jobs (queued, running, ready and failed voice tasks).
Call with no arguments for global status. Optional revision guards both global and
range queries and returns STALE_REVISION if the edit has changed.
For range.state (ready, pending, failed or empty), reason and pendingRanges in seconds,
provide mode, trackIndex (omit for mix), and one complete time pair (startBar/endBar
or startSeconds/endSeconds). paddingMs is optional and applies only to range queries.
If the entire window is missing, missingKeys suggests the bar pair and
missingWindowOptions lists the two alternatives.
The pitch and phoneme queries below support the same optional bar or second window.
For phonemes noteId is a string and matches the source note. Filtering precedes paging.
Supply revision and generation from the previous response. Restart on STALE_GENERATION.
published distinguishes a matching snapshot with no matching rows from missing data.

Use synthesis status and query get_rendered_vocal_pitch or query get_rendered_phonemes with
a single JSON argument such as {"trackIndex":1,"groupIndex":1,"start":1,"limit":128}.
Pages start at 1. Only current matching snapshots are returned. Results can be partial while
busy. No available data may mean a missing singer, disabled synthesis or pending rendering.
Pitch frames contain absolute seconds and MIDI semitones (null for unvoiced). Phonemes include
noteId, 1-based phoneIndex, symbol, actual and predicted boundaries in seconds and error flags.

Limits per script include 256 KiB UTF-8 source, 5 seconds of JS, 100000 calls, 32 MiB of data
through the script API, 16 KiB printed output, 128 edited groups and 512 review rows.
Split large tasks by track or phrase. This is a restricted in-process VM for trusted local agents.
