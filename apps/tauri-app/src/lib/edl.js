// EDL construction for the Rust import DTO (see ImportEdl in
// apps/tauri-app/src-tauri/commands/project.rs).
//
// Pure builders shared by project save and every export path. They were
// previously copy-pasted at four call sites in main.js with drift: the
// save path preserved each clip's multi-segment list while the export
// paths collapsed each clip to a single [start, end] segment, and the
// merge path used 1-based ids. Those behaviors are now explicit options
// instead of accidental differences between copies.

/**
 * Map UI project clips to import-DTO clips.
 *
 * @param {Array<{path: string, start: number, end: number,
 *                segments?: Array<{start: number, end: number}>}>} clips
 * @param {{preserveSegments?: boolean, idBase?: number}} [options]
 *   preserveSegments: keep a clip's `segments` list when present (project
 *     save), otherwise emit one segment from its start/end (exports).
 *   idBase: first clip id (0 for project clips, 1 for merge lists).
 */
export function toImportClips(clips, { preserveSegments = false, idBase = 0 } = {}) {
  return clips.map((c, i) => ({
    id: idBase + i,
    path: c.path,
    segments:
      preserveSegments && c.segments && c.segments.length
        ? c.segments.map((sg) => ({ start: sg.start, end: sg.end }))
        : [{ start: c.start, end: c.end }],
  }));
}

/**
 * Build an import-DTO EDL object ready for JSON.stringify + the
 * project_export / project_save commands.
 *
 * @param {{clips: Array, mode: string, preset?: string,
 *          container?: string, destination: string}} args
 */
export function buildEdl({ clips, mode, preset = 'fast', container = 'mp4', destination }) {
  return {
    version: 1,
    clips,
    tracks: [
      { kind: 'video', enabled: true, index: 0 },
      { kind: 'audio', enabled: true, index: 1 },
    ],
    export: {
      mode,
      preset,
      container,
      destination,
    },
  };
}
