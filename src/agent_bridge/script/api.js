// This context has only the typed, project-local operations in api.rs.
"use strict";
function request(method, ...args) {
    const reply = JSON.parse(__host(JSON.stringify({method, args}, (_, value) => {
        if (typeof value === "number" && !Number.isFinite(value)) throw Error("Non-finite number");
        return value;
    })));
    if (reply.error) throw Error(reply.error);
    return reply.value;
}
function print(...args) {
    request("print", args.map(x => typeof x === "string" ? x : JSON.stringify(x)).join(" "));
}
const mew = Object.freeze({
    quarter: request("context").quarter,
    ticks: beats => Math.round(beats * mew.quarter),
    context: () => request("context"),
    tracks: () => request("tracks"),
    voices: () => request("voices"),
    parameters: () => request("parameters"),
    time: () => request("time"),
    secondsAt: position => request("secondsAt", position),
    positionAt: seconds => request("positionAt", seconds),
    tempo: (position, bpm) => request("tempo", position, bpm),
    meter: (bar, numerator, denominator) => request("meter", bar, numerator, denominator),
    addTrack: name => request("addTrack", name),
    renameTrack: (track, name) => request("renameTrack", track, name),
    mixer: (track, patch) => request("mixer", track, patch),
    setVoice: (track, databaseId, revision) => request("setVoice", track, databaseId, revision),
    group(track, group = 1) {
        const call = (name, ...args) => request(name, track, group, ...args);
        return {
            info: () => call("info"),
            capabilities: () => call("capabilities"),
            voiceParameters: () => call("voiceParameters"),
            setVoiceParameters: patch => call("setVoiceParameters", patch),
            vocalModes: () => call("vocalModes"),
            setVocalModes: patch => {
                if (patch === undefined) throw Error("Supply mode values or null to inherit");
                return call("setVocalModes", patch);
            },
            notes: () => call("notes"),
            addNote: note => call("addNote", note),
            updateNote: (id, patch) => call("updateNote", id, patch),
            removeNote: id => call("removeNote", id),
            curve: key => call("curve", key),
            sample: (key, position) => call("sample", key, position),
            setCurve: (key, points, mode = "cubic") => call("setCurve", key, points, mode),
            replaceCurveRange: (key, first, endExclusive, points) =>
                call("replaceCurveRange", key, first, endExclusive, points),
            addPoint: (key, position, value) => call("addPoint", key, position, value),
            clearRange: (key, start, end) => call("clearRange", key, start, end)
        };
    }
});
