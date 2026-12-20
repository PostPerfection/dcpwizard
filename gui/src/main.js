import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Command } from "@tauri-apps/plugin-shell";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { open as _open, save, confirm as tauriConfirm, message as tauriMessage } from "@tauri-apps/plugin-dialog";
import { readTextFile } from "@tauri-apps/plugin-fs";
import { initPreview, loadKeepingTransport, previewSeekOnceLoaded, previewDcp, previewFile, previewTimeline, watchPreviewTimelinePosition, previewNeedsContentKeys, coverPreviewSurface, uncoverPreviewSurface, PREVIEW_SHORTCUTS, isPreviewVisible, stopPreview, setPreviewCrop, setPreviewSubtitleFile, setPreviewCaptionFile, watchPreviewShown, setPreviewPictureFilters, setPreviewContentOutline, previewTakesPictureFilters } from "../../extern/guikit/src/preview.js";
import { previewTarget, previewButtonEnabled, previewButtonTitle, sourcePreviewTarget, PREVIEW_KIND_SOURCE } from "../../extern/guikit/src/preview-target.js";
import { verifyTarget } from "./verify-target.js";
import { progressDisplay } from "./progress-format.js";
import { markerSpecs } from "./marker-specs.js";
import { compositionFrameAt, durationFrames, markerFromPlayerUnavailable, markerTimecode } from "./marker-from-player.js";
import { editRateOf } from "./source-rate.js";
import { initPlaylist, addToPlaylist } from "../../extern/guikit/src/playlist.js";
import { initPlayerControlsPanel } from "../../extern/guikit/src/player-controls-panel.js";
import { initJobsPanel, refreshJobs, startJobsPolling, stopJobsPolling } from "../../extern/guikit/src/jobs.js";
import * as buildsInFlight from "../../extern/guikit/src/builds-in-flight.js";
import { initTimeline, loadTimelineFromCpl, loadTimelineFromProject, setProjectTimelinePlayhead, setProjectTimelineSeeker } from "./timeline.js";
import { initTimelineEditor, playTimelineFromPlayhead, playsWholeTimeline, setTimeline as showTimelineInEditor, setPlayhead as setEditorPlayhead, setReelStarts as setEditorReelStarts, baseClipsInOrder, clipAtFrame, followTimelinePosition, frameAtSeconds } from "../../extern/guikit/src/timeline-editor.js";
import {
  DEFAULT_TIMELINE_FPS,
  TIMELINE_KIND_BY_ASSET_TYPE,
  clipIndexShowing as clipIndexShowingInTimeline,
  clipPreviewSubtitle,
  clipUnprobed,
  emptyTimeline,
  ffprobeVideoInfo,
  firstSoundAsset,
  firstSubtitleAsset,
  parseFrameRate,
  splitTimecodeFrames,
  splitTimecodeSpec,
  timelineFrameAtSourceFrame,
  withFirstClipRate,
  withImportedAsset,
  withNoAudioStream,
  withoutAsset,
  withReelStartingClipsPlaced,
  withSplitAtFrames,
  withUnplacedAssetsFilled,
} from "../../extern/guikit/src/composition-timeline.js";
import { acceptTimelineEdit } from "./timeline-edit.js";
import { containerViewRefusal } from "./container-view.js";
import { builtTimelineWire, clipTrimSpecs, previewTimelineWire, sourceLengthFields, stillLengthSpec, timelineRequestFields, withChannelSets, withClipTrims, withProbedLength, withStillLength } from "./composition-timeline.js";
import { initShortcuts, setActionButtonTooltip } from "../../extern/guikit/src/shortcuts.js";
import { rememberFinishedBuild, finishedBuildRequest, forgetFinishedBuild } from "../../extern/guikit/src/finished-builds.js";
import { SHARED_BINDINGS, THEME_SHORTCUT, POST_BUILD_SHORTCUTS, sidebarViewShortcuts } from "../../extern/guikit/src/shared-shortcuts.js";
import { askForText } from "../../extern/guikit/src/text-dialog.js";
import { loadComponentVersions } from "../../extern/guikit/src/component-versions.js";
import { documentsOrHomeDir } from "../../extern/guikit/src/folders.js";
import { initGpuSettings, fillGpuSettings, gpuSettingsFromForm, applyGpuSetting } from "../../extern/guikit/src/gpu-settings.js";
import { initProjects, readProjectFile, PROJECT_FILE_SHORTCUTS, saveProjectBesidePackage, projectPathBeside, packagePathBeside, existsInScope, moveProjectFile, addRecentProject, getRecentProjects, renderRecentProjects, setWindowTitleStatus } from "../../extern/guikit/src/project.js";
import { serializeForm, restoreFormState, audioMapCells, audioMapSpecFrom, OUTPUT_FIELDS, TEXT_FIELDS, PROJECT_FILE_VERSION, PROJECT_FILE_MIGRATIONS } from "./project-form.js";
import { isChannelSet, channelSetPreviewPath, channelSetStatus, mergeChannelSets, soundSource } from "./channel-set.js";
import { initLoudnessPanel, initLoudnessToolPanel, optionalNumber } from "../../extern/guikit/src/loudness-panel.js";
import { initPreviewResize } from "../../extern/guikit/src/preview-resize.js";
import { initProjectPropertiesLayout, syncPreviewDock } from "../../extern/guikit/src/properties-layout.js";
import { initVerifyReport, setVerifyReportSavable, verifyReportOutputArgs } from "./verify-report.js";
import { parseSidecarProgress, runWithProgress, sidecarProgressDisplay } from "../../extern/guikit/src/sidecar-progress.js";
import { setDragLabel } from "../../extern/guikit/src/drag-label.js";
import { escapeHtml } from "../../extern/guikit/src/html.js";
import { dropIntoJoin, joinedPayload, libraryPayload } from "./library-joins.js";
import { filledRatings, nextRatingRowId, ratingRowsFrom } from "./rating-rows.js";
import { CUSTOM_CONTAINER, rebuildProgressText, rebuildReady, rebuildRequestFrom, sourceSummary } from "./rebuild-form.js";
import { exportRequestFrom, exportProgressText, exportProgressPercent, withMovieExtension, movieExtensions, isMovieFormat, takesCrf } from "./export-form.js";
import { contentKeysFrom } from "./content-keys-form.js";
import { prefilledRecipientKey } from "./recipient-identity.js";
import { outputFileInFolder, qcReportPathBeside, SUBTITLE_CONVERSION_EXTENSION, BURN_IN_EXTENSION, BURN_IN_NAME_PART, TARGET_CONVERSION_EXTENSION } from "./tool-output.js";
import { PREFERRED_PROJECT_CONTROLS, projectDefaultsFromPreferences } from "./project-defaults.js";
import { autoResolutionLabel, detectedValues, probeMayFill } from "./detected-values.js";
import { AUTO_ROUTE_PLACEHOLDER, audioMapHint, audioMapTable, invalidGainSentence, rowAutoRoute } from "../../extern/guikit/src/audio-map-matrix.js";
import { initPresets, savedPresetNamed, applySavedPreset, clearProfileDriven } from "./presets.js";
import {
  chainPaths,
  describeSigner,
  kdmRequest,
  packageSignerArgs,
  recipientCertificateCommand,
  recipientCreationRefusals,
  recipientPaths,
  rewrapRequest,
  signingChainCommand,
  signingChainFrom,
} from "./kdm-form.js";
initPreviewResize("dcpwizard");
initProjectPropertiesLayout("dcpwizard");

// === Browse wrapper (remembers last directory) ===
const LAST_BROWSE_DIR_KEY = "dcpwizard-last-browse-dir";
let lastBrowseDir = localStorage.getItem(LAST_BROWSE_DIR_KEY);
async function open(opts = {}) {
  const result = await _open({ ...opts, defaultPath: opts.defaultPath || lastBrowseDir || undefined });
  if (result) {
    const chosen = opts.multiple ? result[0] : result;
    lastBrowseDir = opts.directory ? chosen : chosen.replace(/[/\\][^/\\]*$/, '');
    localStorage.setItem(LAST_BROWSE_DIR_KEY, lastBrowseDir);
  }
  return result;
}

// === Sidebar navigation ===
document.querySelectorAll(".sidebar-btn[data-view]").forEach((btn) => {
  btn.addEventListener("click", () => switchView(btn.dataset.view));
});

initGpuSettings();

// === Theme toggle ===
document.getElementById("theme-toggle")?.addEventListener("click", () => {
  document.body.classList.toggle("light");
  const btn = document.getElementById("theme-toggle");
  btn.textContent = document.body.classList.contains("light") ? "☀️" : "🌙";
});

// === Keyboard shortcuts ===
function switchView(viewName) {
  document.querySelectorAll(".sidebar-btn").forEach((b) => b.classList.remove("active"));
  document.querySelectorAll(".view").forEach((v) => v.classList.remove("active"));
  const btn = document.querySelector(`.sidebar-btn[data-view="${viewName}"]`);
  if (btn) btn.classList.add("active");
  const view = document.getElementById(`view-${viewName}`);
  if (view) view.classList.add("active");
  if (viewName === "reels") showProjectTimeline();
  if (viewName === "verify") showDefaultVerifyPackage();
  if (viewName === "jobs") { refreshJobs(); startJobsPolling(); } else { stopJobsPolling(); }
  syncPreviewDock();
}

const SHORTCUTS_KEY = "dcpwizard-shortcuts";

const PROJECT_BUTTON_SHORTCUTS = [
  ...PROJECT_FILE_SHORTCUTS,
  { id: "open-dcp", label: "Open DCP", binding: SHARED_BINDINGS.openPackage, buttonId: "btn-open-dcp" },
  { id: "build", label: "Build DCP", binding: SHARED_BINDINGS.build, buttonId: "btn-build" },
  { id: "preview", label: "Preview", binding: SHARED_BINDINGS.preview, buttonId: "btn-preview" },
  { id: "import-video", label: "Import video", binding: SHARED_BINDINGS.importVideo, buttonId: "import-video" },
  { id: "import-image-sequence", label: "Import image sequence", binding: null, buttonId: "import-image-sequence" },
].map((shortcut) => ({ ...shortcut, category: "Project" }));

initShortcuts({
  storageKey: SHORTCUTS_KEY,
  actions: [...PROJECT_BUTTON_SHORTCUTS, ...sidebarViewShortcuts(switchView), ...PREVIEW_SHORTCUTS, ...POST_BUILD_SHORTCUTS, THEME_SHORTCUT],
});

// === Preferences ===
const PREFS_KEY = "dcpwizard-preferences";

// clear of DCI's 250 on purpose: at 250 exactly, rate allocation overshoot is a
// peak bitrate failure, and validators warn from 230 up
const DEFAULT_BANDWIDTH_MBPS = 230;
const DEFAULT_FRAMERATE = 24;
const AUTOMATIC_ENCODE_THREADS = 0;

const PREF_DEFAULTS = {
  standard: "SMPTE", resolution: "auto", framerate: DEFAULT_FRAMERATE,
  encrypt: false, stereo3d: false, validate: true,
  creator: "", facility: "", bandwidth: DEFAULT_BANDWIDTH_MBPS, gpu: false,
  gpuLicense: "", gpuRegistrationUrl: "", encodeThreads: AUTOMATIC_ENCODE_THREADS,
  signingCert: "", signingKey: "", signingIntermediate: "", signingIntermediateKey: "", signingRoot: "",
  recipientCert: "", recipientKey: "", outputDir: "", isdcfNaming: false,
  channels: "5.1", showHintsBeforeBuild: true, detectPictureFindings: false,
};

let currentPreferences = { ...PREF_DEFAULTS };

function getPrefs() {
  return { ...currentPreferences };
}

async function savePrefs(prefs) {
  currentPreferences = { ...PREF_DEFAULTS, ...prefs };
  try {
    await invoke("save_preferences", { preferences: currentPreferences });
    return true;
  } catch (error) {
    setStatus(`Could not save settings: ${error}`);
    return false;
  }
}

async function loadPreferences() {
  try {
    const loaded = await invoke("load_preferences");
    let legacy = {};
    try {
      legacy = JSON.parse(localStorage.getItem(PREFS_KEY)) || {};
    } catch {
      localStorage.removeItem(PREFS_KEY);
    }
    if (Object.keys(legacy).length > 0) {
      const migrated = { ...PREF_DEFAULTS, ...loaded, ...legacy };
      migrated.bandwidth = Math.min(migrated.bandwidth, DEFAULT_BANDWIDTH_MBPS);
      migrated.gpu = migrated.gpu === true;
      delete migrated._version;
      delete migrated.naming;
      currentPreferences = migrated;
      if (await savePrefs(migrated)) localStorage.removeItem(PREFS_KEY);
    } else {
      currentPreferences = { ...PREF_DEFAULTS, ...loaded };
    }
  } catch (error) {
    setStatus(`Could not load settings: ${error}`);
  }

  loadSettings();
}

async function applyStartupPreferences() {
  await applyGpuPreference(getPrefs());
  await loadComponentVersions(invoke);
}

const CERTIFICATE_SETTING_FIELDS = [
  { field: "signingCert", input: "set-signing-cert", browse: "set-browse-signing-cert" },
  { field: "signingKey", input: "set-signing-key", browse: "set-browse-signing-key" },
  { field: "signingIntermediate", input: "set-signing-intermediate", browse: "set-browse-signing-intermediate" },
  { field: "signingIntermediateKey", input: "set-signing-intermediate-key", browse: "set-browse-signing-intermediate-key" },
  { field: "signingRoot", input: "set-signing-root", browse: "set-browse-signing-root" },
  { field: "recipientCert", input: "set-recipient-cert", browse: "set-browse-recipient-cert" },
  { field: "recipientKey", input: "set-recipient-key", browse: "set-browse-recipient-key" },
];

function certificateFieldsFromForm() {
  return Object.fromEntries(
    CERTIFICATE_SETTING_FIELDS.map(({ field, input }) => [field, document.getElementById(input)?.value || ""]),
  );
}

async function saveCertificateFields() {
  return savePrefs({ ...getPrefs(), ...certificateFieldsFromForm() });
}

for (const { input, browse } of CERTIFICATE_SETTING_FIELDS) {
  document.getElementById(browse)?.addEventListener("click", async () => {
    const file = await open({ directory: false });
    if (file) document.getElementById(input).value = file;
  });
}

document.getElementById("set-export-recipient-cert")?.addEventListener("click", async () => {
  const certificate = document.getElementById("set-recipient-cert").value;
  const destination = await save({
    defaultPath: certificate.split(/[/\\]/).pop(),
    filters: [{ name: "Certificate", extensions: ["pem"] }],
  });
  if (!destination) return;
  try {
    await invoke("export_recipient_certificate", { certificate, destination });
    setStatus(`Exported the recipient certificate to ${destination}`);
  } catch (error) {
    setStatus(`Could not export the recipient certificate: ${error}`);
  }
});

document.getElementById("set-import-dcpomatic")?.addEventListener("click", async () => {
  let config;
  try {
    config = await invoke("find_dcpomatic_config");
  } catch (error) {
    setStatus(`${error}, choose the DCP-o-matic config.xml`);
    config = await open({ directory: false, filters: [{ name: "DCP-o-matic config", extensions: ["xml"] }] });
  }
  if (!config) return;
  try {
    const { preferences, thumbprint } = await invoke("import_dcpomatic_identity", { config });
    currentPreferences = { ...PREF_DEFAULTS, ...preferences };
    document.getElementById("set-recipient-cert").value = preferences.recipientCert;
    document.getElementById("set-recipient-key").value = preferences.recipientKey;
    setStatus(`Imported the DCP-o-matic recipient identity, certificate thumbprint ${thumbprint}`);
  } catch (error) {
    setStatus(`Could not import the DCP-o-matic recipient identity: ${error}`);
  }
});

async function runCertificateCommand(args) {
  const result = await Command.sidecar("dcpwizard", args).execute();
  if (result.code !== 0) {
    throw new Error((result.stderr || result.stdout || "the certificate command failed").trim());
  }
}

document.getElementById("set-create-signing-chain")?.addEventListener("click", async () => {
  const organization = await askForText({
    title: "Signing chain",
    label: "Organization name on the certificates",
    value: document.getElementById("set-creator")?.value || "",
  });
  if (!organization) return;
  const directory = await open({ directory: true });
  if (!directory) return;
  try {
    await runCertificateCommand(signingChainCommand(organization, directory));
  } catch (error) {
    setStatus(`Could not create the signing chain: ${error}`);
    return;
  }
  const paths = chainPaths(directory);
  for (const [field, path] of Object.entries(paths)) {
    const input = CERTIFICATE_SETTING_FIELDS.find((entry) => entry.field === field)?.input;
    const element = document.getElementById(input);
    if (element) element.value = path;
  }
  if (!await saveCertificateFields()) return;
  refreshSignerLine();
  setStatus(`Created a signing chain in ${directory}`);
});

document.getElementById("set-create-recipient")?.addEventListener("click", async () => {
  const current = certificateFieldsFromForm();
  const refusals = recipientCreationRefusals(current);
  if (refusals.length) {
    setStatus(refusals[0]);
    return;
  }
  const name = await askForText({
    title: "Recipient certificate",
    label: "Name for this machine",
    value: document.getElementById("set-creator")?.value || "DCP Wizard",
  });
  if (!name) return;
  const directory = await open({ directory: true });
  if (!directory) return;
  const command = recipientCertificateCommand({
    name,
    organization: document.getElementById("set-creator")?.value || name,
    intermediateCert: current.signingIntermediate,
    intermediateKey: current.signingIntermediateKey,
    directory,
  });
  try {
    await runCertificateCommand(command.args);
  } catch (error) {
    setStatus(`Could not create the recipient certificate: ${error}`);
    return;
  }
  const paths = recipientPaths(directory);
  document.getElementById("set-recipient-cert").value = paths.recipientCert;
  document.getElementById("set-recipient-key").value = paths.recipientKey;
  if (!await saveCertificateFields()) return;
  setStatus(`Created a recipient certificate in ${directory}`);
});

// Load prefs into settings form
function loadSettings() {
  const prefs = getPrefs();
  const map = {
    "set-standard": prefs.standard,
    "set-resolution": prefs.resolution,
    "set-framerate": prefs.framerate,
    "set-creator": prefs.creator,
    "set-facility": prefs.facility,
    "set-bandwidth": prefs.bandwidth,
    "set-output-dir": prefs.outputDir,
    "set-encode-threads": prefs.encodeThreads || "",
  };
  for (const { field, input } of CERTIFICATE_SETTING_FIELDS) map[input] = prefs[field];
  for (const [id, val] of Object.entries(map)) {
    const el = document.getElementById(id);
    if (el) el.value = val;
  }
  const naming = document.getElementById("set-isdcf-naming");
  if (naming) naming.checked = prefs.isdcfNaming;
  const showHints = document.getElementById("set-show-hints");
  if (showHints) showHints.checked = prefs.showHintsBeforeBuild;
  const detectPictureFindings = document.getElementById("set-detect-picture-findings");
  if (detectPictureFindings) detectPictureFindings.checked = prefs.detectPictureFindings;
  fillGpuSettings(prefs);
  refreshSignerLine();
}

async function applyGpuPreference(prefs) {
  const gpuFailure = await applyGpuSetting(prefs, prefs.encodeThreads);
  const failureNotice = document.getElementById("set-gpu-failure");
  failureNotice.textContent = gpuFailure ? `Encoding runs on the CPU until this is fixed: ${gpuFailure}` : "";
  failureNotice.hidden = !gpuFailure;
  if (!gpuFailure) return true;
  setStatus(`GPU encoding unavailable: ${gpuFailure}`);
  tauriMessage(`${gpuFailure}\n\nEncoding runs on the CPU until this is fixed. Each job log records this reason on its Accelerator line.`, {
    title: "GPU encoding unavailable",
    kind: "error",
  });
  return false;
}

// Advisory findings the pre-build check made. Returns true to build anyway.
function showHintsDialog(hints) {
  const dialog = document.getElementById("hints-dialog");
  const list = document.getElementById("hints-list");
  const silence = document.getElementById("hints-silence");
  if (!dialog || !list) return Promise.resolve(true);

  list.innerHTML = "";
  for (const hint of hints) {
    const item = document.createElement("li");
    item.textContent = hint;
    list.appendChild(item);
  }
  silence.checked = false;
  coverPreviewSurface();
  dialog.hidden = false;

  return new Promise((resolve) => {
    const close = (build) => {
      dialog.hidden = true;
      uncoverPreviewSurface();
      if (silence.checked) savePrefs({ ...getPrefs(), showHintsBeforeBuild: false });
      loadSettings();
      document.getElementById("hints-build").removeEventListener("click", onBuild);
      document.getElementById("hints-back").removeEventListener("click", onBack);
      resolve(build);
    };
    const onBuild = () => close(true);
    const onBack = () => close(false);
    document.getElementById("hints-build").addEventListener("click", onBuild);
    document.getElementById("hints-back").addEventListener("click", onBack);
  });
}

document.getElementById("settings-form")?.addEventListener("submit", async (e) => {
  e.preventDefault();
  const prefs = {
    ...getPrefs(),
    standard: document.getElementById("set-standard")?.value,
    resolution: document.getElementById("set-resolution")?.value,
    framerate: parseInt(document.getElementById("set-framerate")?.value) || DEFAULT_FRAMERATE,
    creator: document.getElementById("set-creator")?.value,
    facility: document.getElementById("set-facility")?.value,
    bandwidth: parseInt(document.getElementById("set-bandwidth")?.value) || DEFAULT_BANDWIDTH_MBPS,
    ...Object.fromEntries(
      CERTIFICATE_SETTING_FIELDS.map(({ field, input }) => [field, document.getElementById(input)?.value]),
    ),
    outputDir: document.getElementById("set-output-dir")?.value,
    isdcfNaming: document.getElementById("set-isdcf-naming")?.checked || false,
    showHintsBeforeBuild: !!document.getElementById("set-show-hints")?.checked,
    detectPictureFindings: !!document.getElementById("set-detect-picture-findings")?.checked,
    ...gpuSettingsFromForm(),
    encodeThreads:
      parseInt(document.getElementById("set-encode-threads")?.value) || AUTOMATIC_ENCODE_THREADS,
  };
  const gpuApplied = await applyGpuPreference(prefs);
  if (!await savePrefs(prefs)) return;
  takeProjectDefaultsFromPreferences();
  refreshSignerLine();
  refreshPackageNamePreview();
  if (gpuApplied) setStatus("Settings saved");
});

document.getElementById("set-reset")?.addEventListener("click", async () => {
  try {
    await invoke("reset_preferences");
    localStorage.removeItem(PREFS_KEY);
    location.reload();
  } catch (error) {
    setStatus(`Could not reset settings: ${error}`);
  }
});

const preferencesLoaded = loadPreferences();
preferencesLoaded.then(applyStartupPreferences);

// === Project State ===
const project = {
  title: "",
  assets: [],  // {id, type: 'video'|'audio'|'subtitle', path, name, meta}
  compositions: [
    { id: 1, name: "Main", contentKind: "feature", timeline: emptyTimeline(DEFAULT_TIMELINE_FPS) }
  ],
  activeComposition: 0,  // index into compositions[]
};

// the timeline holds asset ids
function activeTimeline() {
  return project.compositions[project.activeComposition].timeline;
}

function assetById(assetId) {
  return project.assets.find((asset) => asset.id === assetId);
}

function assetPath(assetId) {
  return assetById(assetId).path;
}

let nextAssetId = 1;

// === OS file drop (Tauri webview drag-drop) ===
// A webview's HTML drop event exposes no filesystem path (f.path is Electron
// only). Tauri's native drag-drop event carries absolute paths.
const dropOverlay = document.getElementById("drop-overlay");

getCurrentWebview().onDragDropEvent((event) => {
  const p = event.payload;
  if (p.type === "over" || p.type === "enter") {
    if (dropOverlay) dropOverlay.hidden = false;
  } else if (p.type === "drop") {
    if (dropOverlay) dropOverlay.hidden = true;
    importAssetsFromPaths(p.paths.map((path) => [path, guessType(path)]));
  } else {
    // "leave" / "cancel"
    if (dropOverlay) dropOverlay.hidden = true;
  }
});

// the extensions detect_subtitle_kind in the core reads
const TIMED_TEXT_EXTENSIONS = ['srt','ass','ssa','vtt','webvtt','pac','stl','scc','mks','mkv','fcpxml','xml'];

function guessType(name) {
  const ext = name.split('.').pop().toLowerCase();
  if (['mp4','mkv','mov','avi','mxf','webm','j2c','tiff','tif','dpx','exr'].includes(ext)) return 'video';
  if (['wav','aiff','flac','mp3','pcm'].includes(ext)) return 'audio';
  if (TIMED_TEXT_EXTENSIONS.includes(ext)) return 'subtitle';
  return 'video';
}

// === Asset import ===
document.getElementById("import-video")?.addEventListener("click", async () => {
  const paths = await open({
    directory: false, multiple: true,
    filters: [
      { name: 'Video', extensions: ['mp4','mkv','mov','avi','mxf','webm'] },
      { name: 'Still image', extensions: ['png','jpg','jpeg','tif','tiff','bmp','dpx','exr'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (paths) importAssetsFromPaths(paths.map((path) => [path, guessType(path)]));
});

document.getElementById("import-image-sequence")?.addEventListener("click", async () => {
  const directories = await open({ directory: true, multiple: true });
  for (const directory of directories ?? []) importAssetFromPath(directory, 'video', { noAudioStream: true });
});

document.getElementById("import-audio")?.addEventListener("click", async () => {
  const paths = await open({
    directory: false, multiple: true,
    filters: [
      { name: 'Audio', extensions: ['wav','aiff','flac','mp3'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (paths) importAssetsFromPaths(paths.map((path) => [path, 'audio']));
});

document.getElementById("import-subtitle")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Subtitle', extensions: TIMED_TEXT_EXTENSIONS },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) importAssetFromPath(path, 'subtitle');
});

function fillTimelineFromUnplacedAssets() {
  storeActiveTimeline(withUnplacedAssetsFilled(activeTimeline(), project.assets));
}

async function importAssetsFromPaths(pathsWithTypes) {
  for (const [path, type] of pathsWithTypes) importAssetFromPath(path, type);
  if (pathsWithTypes.some(([, type]) => type === 'audio')) await groupAudioIntoChannelSets();
}

// mono WAVs named <stem>_L.wav, <stem>.R.wav and so on become one sound asset
async function groupAudioIntoChannelSets() {
  const audioPaths = project.assets
    .filter((asset) => asset.type === 'audio')
    .flatMap((asset) => (isChannelSet(asset) ? asset.channelFiles.map((file) => file.path) : [asset.path]));
  const groups = await invoke("group_channel_files", { paths: audioPaths });
  const { assets, absorbedInto } = mergeChannelSets(project.assets, groups, () => nextAssetId++);
  if (absorbedInto.size === 0) return;
  project.assets = assets;
  for (const composition of project.compositions) composition.timeline = withChannelSets(composition.timeline, absorbedInto);
  fillTimelineFromUnplacedAssets();
  renderAssets();
  showActiveTimeline();
  setStatus(channelSetStatus([...new Set(absorbedInto.values())], groups));
}

function importAssetFromPath(path, type, { noAudioStream = false } = {}) {
  const name = path.split(/[/\\]/).pop();
  const asset = { id: nextAssetId++, type, path, name, meta: '', ...(noAudioStream ? { noAudioStream } : {}) };
  project.assets.push(asset);
  storeActiveTimeline(withImportedAsset(activeTimeline(), asset));

  renderAssets();
  showActiveTimeline();
  setStatus(`Imported: ${name}`);

  // Auto-detect video properties
  if (type === 'video') {
    Promise.all([probeVideo(path), probeSourceLength(asset)]).then(async ([info, length]) => {
      // a still has no rate of its own
      const probed = info && asset.still ? { ...info, fps: null } : info;
      if (probed) {
        asset.meta = probed.fps ? `${probed.width}×${probed.height} ${probed.fps}` : `${probed.width}×${probed.height}`;
        asset.width = probed.width;
        asset.height = probed.height;
        asset.pixelAspect = probed.pixelAspect;
        asset.fps = probed.fps;
      } else if (length.kind === "counted") {
        const raster = await probeSourceRaster(asset);
        asset.meta = raster ? `${raster.width}×${raster.height} ${length.frames} frames` : `${length.frames} frames`;
      }
      if (!project.assets.includes(asset)) return;
      takeProbedLength(asset);
      if (probed && !probed.hasAudio) takeNoAudioStream(asset);
      if (probed && project.assets.filter(a => a.type === 'video').length === 1) showDetectedValues(probed);
      refreshPackageNamePreview();
      renderAssets();
    }, (error) => {
      if (!project.assets.includes(asset)) return;
      takeAssetOut(asset);
      tauriMessage(error.message, { title: `${name} was not added`, kind: "error" });
    });
  }
}

// a clip from an older project file holds 0 frames until its source is probed
async function probeUnprobedClips() {
  const clips = project.compositions.flatMap((composition) => composition.timeline.clips);
  const pictures = new Set(clips.filter(clipUnprobed).map((clip) => clip.picture));
  const probes = await Promise.allSettled([...pictures].map(async (assetId) => {
    const asset = assetById(assetId);
    await probeSourceLength(asset);
    return asset;
  }));
  for (const probe of probes) {
    if (probe.status === "fulfilled") takeProbedLength(probe.value);
  }
  project.compositions = project.compositions.map(withReelStartingClipsPlaced);
  showActiveTimeline();
  const failed = probes.find((probe) => probe.status === "rejected");
  if (failed) throw failed.reason;
}

// clips placed before their source was probed get its length and rate
function takeProbedLength(asset) {
  project.compositions = project.compositions.map((composition) => ({
    ...composition,
    timeline: withFirstClipRate(withProbedLength(composition.timeline, asset), assetById),
  }));
  takeTrimFields();
  showActiveTimeline();
}

function takeNoAudioStream(asset) {
  asset.noAudioStream = true;
  project.compositions = project.compositions.map((composition) => ({
    ...composition,
    timeline: withNoAudioStream(composition.timeline, asset.id),
  }));
  showActiveTimeline();
}

function renderAssets() {
  const list = document.getElementById("asset-list");
  if (!list) return;

  if (project.assets.length === 0) {
    list.innerHTML = '<div class="asset-empty"><p>Drag & drop video/audio files here<br>or use the buttons above</p></div>';
    return;
  }

  const icons = { video: '🎬', audio: '🔊', subtitle: '📝' };
  const channelFileList = (a) => isChannelSet(a)
    ? `<div class="asset-files">${a.channelFiles.map(f => `<div><span class="asset-file-lane">${f.lane}</span> ${f.path.split(/[/\\]/).pop()}</div>`).join('')}</div>`
    : '';
  list.innerHTML = project.assets.map(a => `
    <div class="asset-item${isChannelSet(a) ? ' channel-set' : ''}" data-asset-id="${a.id}" draggable="true" tabindex="0">
      <span class="asset-icon">${icons[a.type]}</span>
      <span class="asset-name" title="${escapeHtml(a.path ?? a.name)}">${escapeHtml(a.name)}</span>
      <span class="asset-meta">${a.meta || a.type}</span>
      <button class="asset-remove" type="button" data-remove-id="${a.id}" aria-label="Remove ${escapeHtml(a.name)} from project">Remove</button>
      ${channelFileList(a)}
    </div>
  `).join('');

  // Make assets draggable onto the timeline
  list.querySelectorAll('.asset-item').forEach(el => {
    el.addEventListener('dragstart', (e) => {
      e.dataTransfer.setData('text/plain', el.dataset.assetId);
      setDragLabel(e, el.querySelector('.asset-name').textContent);
    });
    el.addEventListener('contextmenu', (e) => {
      showContextMenu(e, parseInt(el.dataset.assetId));
    });
    el.addEventListener('click', (event) => {
      const asset = project.assets.find(a => a.id === parseInt(el.dataset.assetId));
      if (!asset) return;
      if ((event.ctrlKey || event.metaKey) && el.classList.contains("selected")) {
        clearPreviewSelection();
        return;
      }
      const previewPath = channelSetPreviewPath(asset);
      if (previewPath) selectPreview("source", previewPath);
      else setStatus(CHANNEL_SET_PREVIEW_STATUS);
    });
    el.addEventListener('dblclick', (event) => {
      if (!event.target.closest('.asset-remove')) previewAsset(Number(el.dataset.assetId));
    });
    el.addEventListener('keydown', (event) => {
      if (event.target !== el || (event.key !== "Enter" && event.key !== "Delete")) return;
      event.preventDefault();
      if (event.key === "Delete") {
        if (!event.repeat) removeAsset(Number(el.dataset.assetId));
      } else {
        previewAsset(Number(el.dataset.assetId));
      }
    });
  });
  list.querySelectorAll('.asset-remove').forEach(el => {
    el.addEventListener('click', (e) => { e.stopPropagation(); removeAsset(parseInt(el.dataset.removeId)); });
  });

  // Re-apply filter
  const q = document.getElementById("asset-filter")?.value?.toLowerCase() || "";
  if (q) {
    list.querySelectorAll('.asset-item').forEach(el => {
      const name = el.querySelector(".asset-name")?.textContent?.toLowerCase() || "";
      el.style.display = name.includes(q) ? "" : "none";
    });
  }

  applyPreviewSelection();
}

const CHANNEL_SET_PREVIEW_STATUS = "A channel set previews after the build";

function previewAsset(assetId) {
  const asset = project.assets.find(a => a.id === assetId);
  if (!asset) return;
  const previewPath = channelSetPreviewPath(asset);
  if (previewPath) previewSource(previewPath);
  else setStatus(CHANNEL_SET_PREVIEW_STATUS);
}

function soundTrackLabel(sound) {
  if (!sound) return 'Drop audio here';
  return isChannelSet(sound) ? `${sound.name}, ${sound.channelFiles.length} channels` : sound.name;
}

const CHANNEL_SET_ON_CLIP_STATUS = "A channel set sounds over the whole timeline: drop it on the Sound label";

function assetName(assetId) {
  const asset = assetById(assetId);
  return asset.type === 'audio' ? soundTrackLabel(asset) : asset.name;
}

// the build's own count: an image file is a still, a folder counts its images
async function probeSourceLength(asset) {
  let length;
  try {
    length = await invoke("picture_source_length", { picture: asset.path });
  } catch (cause) {
    const error = new Error(`Could not read the length of ${asset.name}: ${cause}`);
    setStatus(error.message);
    throw error;
  }
  Object.assign(asset, sourceLengthFields(length));
  return length;
}

// ffprobe cannot open a folder, so an image sequence is measured from its first image
async function probeSourceRaster(asset) {
  let raster;
  try {
    raster = await invoke("picture_source_raster", { picture: asset.path });
  } catch (error) {
    setStatus(`Could not read the size of ${asset.name}: ${error}`);
    return null;
  }
  asset.width = raster.width;
  asset.height = raster.height;
  return raster;
}

async function sourceLength(assetId) {
  const asset = assetById(assetId);
  if (asset.still) return { kind: "still" };
  if (asset.frames) return { kind: "counted", frames: asset.frames };
  return probeSourceLength(asset);
}

function storeActiveTimeline(timeline) {
  project.compositions[project.activeComposition].timeline = timeline;
}

function timelineEdited(timeline) {
  const accepted = acceptTimelineEdit(timeline, assetById);
  if (accepted === null) {
    showTimelineInEditor(activeTimeline());
    setStatus(CHANNEL_SET_ON_CLIP_STATUS);
    return;
  }
  storeActiveTimeline(accepted);
  if (accepted !== timeline) showTimelineInEditor(accepted);
  afterTimelineChange();
}

function playTimeline(timeline, { paused }) {
  previewedPackage = null;
  const compositionName = project.compositions[project.activeComposition].name;
  return previewTimeline(previewTimelineWire(timeline, assetById), unpackagedJobRequest(), compositionName, { paused });
}

function showActiveTimeline() {
  showTimelineInEditor(activeTimeline());
  afterTimelineChange();
}

function afterTimelineChange() {
  previewedClipIndex = clipIndexShowing(previewShownPath, previewedClipIndex);
  refreshReelSplitFields();
  refreshTrimFields();
  refreshAudioMapMatrix();
  refreshPackageNamePreview();
  refreshMarkerFromPlayerButtons();
  refreshContainerViewAvailability();
  refreshPicturePlacement();
  refreshPullUpHint();
  refreshTimelineProblem();
  updateStatusStats();
  if (document.getElementById("view-reels").classList.contains("active")) showProjectTimeline();
}

initTimelineEditor(document.getElementById("timeline-editor"), {
  fps: DEFAULT_TIMELINE_FPS,
  reelWord: "reel",
  assetName,
  assetKind: (assetId) => TIMELINE_KIND_BY_ASSET_TYPE[assetById(assetId).type],
  sourceLength,
  noAudioStream: (assetId) => assetById(assetId).noAudioStream,
  onChange: timelineEdited,
  previewShowsClipSource: () => previewedClipIndex !== null,
  previewClipSource: previewClipSourceAt,
  pickClipSource: (assetId) => selectPreview("source", assetPath(assetId)),
  unpickClipSource: (assetId) => {
    if (selectedPreview?.path === assetPath(assetId)) clearPreviewSelection();
  },
  playTimeline,
  seekTimeline: previewSeekOnceLoaded,
  previewShowsBuiltPackage: previewShowsProjectPackage,
  seekBuiltPackage: seekProjectPackage,
  loadKeepingTransport,
});

// === Reels ===
// the split fields drive a timeline of one clip, and its reel starts mirror the split timecodes
const REEL_SPLIT_FIELD_IDS = ["prop-reel-length", "prop-split-at", "prop-split-chapters"];
const TRIM_START_FIELD_ID = "prop-trim-start";
const TRIM_END_FIELD_ID = "prop-trim-end";
const STILL_LENGTH_FIELD_ID = "prop-still-length";
const CLIP_LENGTH_FIELD_IDS = [TRIM_START_FIELD_ID, TRIM_END_FIELD_ID, STILL_LENGTH_FIELD_ID];
const splitAtField = document.getElementById("prop-split-at");

// the build probes, places and names the package from this clip, as { index, clip }
function firstBaseClip(timeline) {
  return baseClipsInOrder(timeline)[0] ?? null;
}

function timelineEditRate() {
  const firstClip = firstBaseClip(activeTimeline())?.clip;
  const sourceRate = firstClip ? assetById(firstClip.picture).fps : null;
  return editRateOf(document.getElementById("prop-framerate")?.value, sourceRate, DEFAULT_FRAMERATE);
}

function sameFrames(first, second) {
  return first.length === second.length && first.every((frame, index) => frame === second[index]);
}

function refreshReelSplitFields() {
  const multiClip = activeTimeline().clips.length > 1;
  for (const id of [...REEL_SPLIT_FIELD_IDS, ...CLIP_LENGTH_FIELD_IDS]) document.getElementById(id).disabled = multiClip;
  const oneStill = !multiClip && activeTimeline().clips[0]?.still === true;
  for (const id of [TRIM_START_FIELD_ID, TRIM_END_FIELD_ID]) document.getElementById(id).disabled ||= oneStill;
  document.getElementById("prop-reel-split-hint").hidden = !multiClip;
  document.getElementById("prop-clip-length-hint").hidden = !multiClip;
  if (multiClip) return;
  const editRate = timelineEditRate();
  const typedFrames = splitTimecodeFrames(splitAtField.value, editRate);
  const { reelStarts } = activeTimeline();
  if (typedFrames === null || sameFrames(typedFrames, reelStarts)) return;
  splitAtField.value = splitTimecodeSpec(reelStarts, editRate);
}

function withSplitAtReelStarts(timeline) {
  return withSplitAtFrames(timeline, splitTimecodeFrames(splitAtField.value, timelineEditRate()));
}

splitAtField.addEventListener("input", () => {
  const mirrored = withSplitAtReelStarts(activeTimeline());
  if (mirrored !== activeTimeline()) setEditorReelStarts(mirrored.reelStarts);
});

function refreshTrimFields() {
  const { clips } = activeTimeline();
  if (clips.length !== 1 || clips[0].frames === 0) return;
  const { trimStart, trimEnd } = clipTrimSpecs(clips[0]);
  document.getElementById(TRIM_START_FIELD_ID).value = trimStart;
  document.getElementById(TRIM_END_FIELD_ID).value = trimEnd;
  if (clips[0].still) document.getElementById(STILL_LENGTH_FIELD_ID).value = stillLengthSpec(clips[0]);
}

// false when the clip cannot take the typed trims, which the status names
function takeTrimFields() {
  const editRate = timelineEditRate();
  try {
    const trimStartFrames = fieldFrames(TRIM_START_FIELD_ID, "Trim start", editRate);
    const trimEndFrames = fieldFrames(TRIM_END_FIELD_ID, "Trim end", editRate);
    storeActiveTimeline(withClipTrims(activeTimeline(), trimStartFrames, trimEndFrames));
  } catch (error) {
    setStatus(error.message);
    return false;
  }
  return true;
}

for (const id of [TRIM_START_FIELD_ID, TRIM_END_FIELD_ID]) {
  document.getElementById(id).addEventListener("change", () => {
    if (takeTrimFields()) showActiveTimeline();
  });
}

document.getElementById(STILL_LENGTH_FIELD_ID).addEventListener("change", () => {
  try {
    const holdFrames = fieldFrames(STILL_LENGTH_FIELD_ID, "Still length", timelineEditRate());
    storeActiveTimeline(withStillLength(activeTimeline(), holdFrames));
  } catch (error) {
    setStatus(error.message);
    return;
  }
  showActiveTimeline();
});

// === Source picture ===

document.getElementById("prop-auto-crop")?.addEventListener("click", async () => {
  const clip = previewedOrFirstClip();
  const video = clip ? assetPath(clip.picture) : null;
  const plan = document.getElementById("prop-crop-plan");
  if (!video) { tauriMessage("Import a video asset first"); return; }
  // a threshold of 0 means pure black only, so it must not fall back to the default
  const threshold = parseFloat(document.getElementById("prop-auto-crop-threshold")?.value);
  try {
    const crop = await invoke("detect_source_crop", {
      videoPath: video,
      threshold: Number.isNaN(threshold) ? null : threshold,
      resolution: document.getElementById("prop-resolution")?.value || null,
    });
    for (const side of CROP_SIDES) {
      const field = document.getElementById(`prop-crop-${side}`);
      if (field) field.value = crop[side];
    }
    refreshPreviewCrop();
    refreshPackageNamePreview();
    if (plan) plan.textContent = crop.description;
    refreshPicturePlacement();
  } catch (e) {
    if (plan) plan.textContent = "";
    tauriMessage(String(e), { title: "Auto-crop failed", kind: "error" });
  }
});

const PICTURE_PLACEMENT_CONTROLS = [
  "prop-picture-scale", "prop-picture-offset-x", "prop-picture-offset-y",
  "prop-crop-left", "prop-crop-right", "prop-crop-top", "prop-crop-bottom",
  "prop-fill-crop", "prop-rotate", "prop-flip", "prop-resolution", "prop-deinterlace", "prop-denoise",
];
// a slow answer must not overwrite the one for a later edit
let picturePlacementRequest = 0;
const containerViewToggle = document.getElementById("prop-preview-in-container");
const containerViewHint = document.getElementById("prop-preview-in-container-hint");
// the timeline clip whose picture the preview plays, null for any other file
let previewedClipIndex = null;
// where the build places that clip's picture, null until a placement answer is in
let previewedPicturePlacement = null;
// the picture path the container view was last checked against
let containerViewCheckedPath;
let previewedClipTakesFilters = true;

function clipIndexShowing(path, likelyIndex) {
  return clipIndexShowingInTimeline(activeTimeline(), path, likelyIndex, assetById);
}

// crop detection, placement and the container view follow the clip on screen
function previewedOrFirstClip() {
  const timeline = activeTimeline();
  if (previewedClipIndex === null) return firstBaseClip(timeline)?.clip ?? null;
  return timeline.clips[previewedClipIndex] ?? null;
}

function unpackagedJobRequest() {
  return jobRequestFor(activeTimeline(), { title: "", output: "", encrypt: false, keyOut: "" });
}

function picturePlacementOf(clipIndex) {
  return invoke("picture_placement", { request: unpackagedJobRequest(), clipIndex });
}

async function refreshPicturePlacement() {
  const plan = document.getElementById("prop-crop-plan");
  const first = firstBaseClip(activeTimeline());
  if (!plan || !first) return;
  const requestNumber = ++picturePlacementRequest;
  const resolvesAuto = resolutionSelect.value === "auto";
  const previewedClip = previewedOrFirstClip();
  const placesPreviewedClip = containerViewToggle.checked && previewedClip.picture !== first.clip.picture;
  const [placement, previewedPlacement] = await Promise.allSettled([
    picturePlacementOf(first.index),
    placesPreviewedClip ? picturePlacementOf(previewedClipIndex) : null,
  ]);
  if (requestNumber !== picturePlacementRequest) return;
  const placed = placement.status === "fulfilled";
  plan.textContent = placed ? placement.value.description : String(placement.reason);
  if (placed && resolvesAuto) {
    autoResolutionOption.textContent = autoResolutionLabel([placement.value.containerWidth, placement.value.containerHeight]);
  }
  const shown = placesPreviewedClip ? previewedPlacement : placement;
  previewedPicturePlacement = shown.status === "fulfilled" ? shown.value : null;
  sendContainerViewFilters();
}

for (const id of PICTURE_PLACEMENT_CONTROLS) {
  document.getElementById(id)?.addEventListener("input", refreshPicturePlacement);
}

let pullUpHintRequest = 0;
const pullUpHint = document.getElementById("prop-pull-up-hint");

async function refreshPullUpHint() {
  const requestNumber = ++pullUpHintRequest;
  if (!firstBaseClip(activeTimeline())) {
    pullUpHint.hidden = true;
    return;
  }
  let sentence;
  try {
    sentence = await invoke("pull_up_hint", { request: unpackagedJobRequest() });
  } catch (e) {
    sentence = String(e);
  }
  if (requestNumber !== pullUpHintRequest) return;
  pullUpHint.textContent = sentence ?? "";
  pullUpHint.hidden = sentence === null;
}

document.getElementById("prop-framerate").addEventListener("input", refreshPullUpHint);

let timelineProblemRequest = 0;
const timelineProblem = document.getElementById("timeline-problem");

async function refreshTimelineProblem() {
  const requestNumber = ++timelineProblemRequest;
  const { timeline } = unpackagedJobRequest();
  let problem = null;
  if (timeline) {
    try {
      await invoke("check_timeline", { timeline });
    } catch (e) {
      problem = String(e);
    }
  }
  if (requestNumber !== timelineProblemRequest) return;
  timelineProblem.textContent = problem ?? "";
  timelineProblem.hidden = problem === null;
}

function sendContainerViewFilters() {
  if (!isPreviewVisible()) return;
  const showsContainer = containerViewToggle.checked && !containerViewToggle.disabled && previewedClipIndex !== null;
  const placement = showsContainer ? previewedPicturePlacement : null;
  setPreviewPictureFilters(placement?.filters ?? null);
  setPreviewContentOutline(placement && {
    x: placement.pictureX,
    y: placement.pictureY,
    width: placement.pictureWidth,
    height: placement.pictureHeight,
  });
}

containerViewToggle.addEventListener("change", () => {
  if (containerViewToggle.checked) refreshPicturePlacement();
  else sendContainerViewFilters();
});

async function refreshContainerViewAvailability() {
  const clip = previewedOrFirstClip();
  const path = clip ? assetPath(clip.picture) : null;
  if (path !== containerViewCheckedPath) {
    containerViewCheckedPath = path;
    const takesFilters = path === null || (await previewTakesPictureFilters(path));
    if (path !== containerViewCheckedPath) return;
    previewedClipTakesFilters = takesFilters;
  }
  const refusal = containerViewRefusal(activeTimeline(), previewedClipTakesFilters);
  containerViewToggle.disabled = refusal !== null;
  containerViewHint.textContent = refusal ?? "";
  containerViewHint.hidden = refusal === null;
  sendContainerViewFilters();
}

// === Audio channel mapping matrix ===

// the sound and settings the drawn matrix belongs to, so re-rendering the timeline does not throw
// away gains the user has typed
let audioMapSource = null;
let audioMapSettings = null;
let audioMapDrawn = Promise.resolve();
let audioMapRequest = 0;
// the panel answer the drawn matrix came from, null while none is drawn
let drawnAudioMapPanel = null;
const audioMapGrid = document.getElementById("prop-audio-map");
const upmixSelect = document.getElementById("prop-upmix");
const inputOrderSelect = document.getElementById("prop-audio-input-order");
const inputOrderHint = document.getElementById("prop-audio-input-order-hint");

async function refreshInputOrderField(channelSet) {
  const field = await invoke("input_order_field", {
    upmix: upmixSelect.value,
    channelSet,
    audioInputOrder: inputOrderSelect.value,
  });
  inputOrderSelect.disabled = field.disabled;
  inputOrderHint.textContent = field.hint ?? "";
  inputOrderHint.hidden = field.hint === null;
}

function typedAudioMapCells() {
  return [...document.querySelectorAll("#prop-audio-map input")]
    .filter((cell) => cell.value.trim())
    .map((cell) => ({ input: cell.dataset.input, lane: cell.dataset.lane, value: cell.value }));
}

function embeddedSoundPicture(timeline) {
  const firstClip = firstBaseClip(timeline)?.clip;
  if (firstClip?.sound.kind !== "embedded") return null;
  return assetById(firstClip.picture).path;
}

function refreshAudioMapMatrix() {
  const timeline = activeTimeline();
  const soundAsset = firstSoundAsset(timeline, assetById);
  const { audioPath, audioChannelFiles } = soundSource(soundAsset);
  const embeddedPicture = soundAsset ? null : embeddedSoundPicture(timeline);
  refreshInputOrderField(Boolean(audioChannelFiles));
  const sound = audioPath ?? audioChannelFiles?.join("\n") ?? embeddedPicture;
  const settings = `${inputOrderSelect.value} ${upmixSelect.value}`;
  if (sound === audioMapSource && settings === audioMapSettings) return audioMapDrawn;
  const keptCells = sound === audioMapSource ? typedAudioMapCells() : [];
  audioMapSource = sound;
  audioMapSettings = settings;
  audioMapDrawn = drawAudioMapMatrix({ audioPath, audioChannelFiles, embeddedPicture, keptCells });
  return audioMapDrawn;
}

async function drawAudioMapMatrix({ audioPath, audioChannelFiles, embeddedPicture, keptCells }) {
  const hint = document.getElementById("prop-audio-map-hint");
  const requestNumber = ++audioMapRequest;
  audioMapGrid.innerHTML = "";
  drawnAudioMapPanel = null;
  if (!audioPath && !audioChannelFiles && !embeddedPicture) {
    hint.textContent = "Import a sound asset, or a video that carries sound, to map its channels.";
    return;
  }
  let panel;
  try {
    panel = await invoke("probe_audio_map", {
      audioPath,
      channelFiles: audioChannelFiles,
      embeddedSoundPicture: embeddedPicture,
      audioInputOrder: inputOrderSelect.value,
      upmix: upmixSelect.value,
    });
  } catch (e) {
    if (requestNumber === audioMapRequest) hint.textContent = String(e);
    return;
  }
  if (requestNumber !== audioMapRequest) return;
  audioMapGrid.innerHTML = audioMapTable(panel);
  drawnAudioMapPanel = panel;
  for (const { input, lane, value } of keptCells) {
    const cell = audioMapGrid.querySelector(`input[data-input="${input}"][data-lane="${lane}"]`);
    if (cell) cell.value = value;
  }
  showAutoRoutes();
  showAudioMapHint();
  audioMapGrid.querySelectorAll("input").forEach(cell => {
    // the mouseup that ends a click collapses the selected 0 the focus handler writes
    cell.addEventListener("mousedown", () => {
      if (!cell.value.trim()) cell.addEventListener("mouseup", (event) => event.preventDefault(), { once: true });
    });
    cell.addEventListener("focus", () => {
      if (cell.value.trim()) return;
      cell.value = "0";
      cell.select();
      showRowAutoRoute(cell.closest("tr"));
    });
  });
}

function showRowAutoRoute(row) {
  const autoCell = row.querySelector("input.auto-routed");
  if (!autoCell) return;
  if (rowAutoRoute(audioMapRow(row))) autoCell.placeholder = AUTO_ROUTE_PLACEHOLDER;
  else autoCell.removeAttribute("placeholder");
}

function showAutoRoutes() {
  for (const row of audioMapGrid.querySelectorAll("tbody tr")) showRowAutoRoute(row);
}

function showAudioMapHint() {
  if (!drawnAudioMapPanel) return;
  const hasTypedGains = typedAudioMapCells().length > 0;
  document.getElementById("prop-audio-map-hint").textContent =
    audioMapGainProblem() ?? audioMapHint(drawnAudioMapPanel, { hasTypedGains });
}

function audioMapGainProblem() {
  const cells = [...audioMapGrid.querySelectorAll("tbody tr")].flatMap((row) => {
    const channelName = row.querySelector("th").title;
    return [...row.querySelectorAll("input")].map((cell) => ({ channelName, lane: cell.dataset.lane, value: cell.value }));
  });
  return invalidGainSentence(cells);
}

audioMapGrid.addEventListener("input", (event) => {
  showRowAutoRoute(event.target.closest("tr"));
  showAudioMapHint();
});

upmixSelect.addEventListener("change", refreshAudioMapMatrix);
inputOrderSelect.addEventListener("change", refreshAudioMapMatrix);

// The grid as an IN:LANE@GAIN spec, or null when nothing is typed.
function audioMapSpec() {
  return audioMapSpecFrom([...document.querySelectorAll("#prop-audio-map tbody tr")].map(audioMapRow));
}

function audioMapRow(row) {
  const cells = [...row.querySelectorAll("input")];
  return {
    typed: cells.filter((cell) => cell.value.trim()).map((cell) => ({ lane: cell.dataset.lane, gain: cell.value.trim() })),
    autoRoute: cells.find((cell) => cell.classList.contains("auto-routed"))?.dataset.lane ?? null,
  };
}

// the number of routes the drawn matrix has no cell for
async function fillAudioMap(spec) {
  await refreshAudioMapMatrix();
  for (const cell of document.querySelectorAll("#prop-audio-map input")) cell.value = "";
  let unroutedCells = 0;
  for (const { input, lane, gain } of audioMapCells(spec)) {
    const cell = document.querySelector(`#prop-audio-map input[data-input="${input}"][data-lane="${lane}"]`);
    if (cell) cell.value = gain;
    else unroutedCells += 1;
  }
  showAutoRoutes();
  showAudioMapHint();
  return unroutedCells;
}

// === Multi-CPL Management ===
let nextCplId = 2;

function renderCplTabs() {
  const container = document.getElementById("cpl-tabs");
  if (!container) return;
  container.innerHTML = "";
  project.compositions.forEach((cpl, idx) => {
    const tab = document.createElement("button");
    tab.className = "cpl-tab" + (idx === project.activeComposition ? " active" : "");
    tab.dataset.cpl = idx;
    tab.textContent = cpl.name;
    if (project.compositions.length > 1) {
      const rm = document.createElement("span");
      rm.className = "cpl-tab-remove";
      rm.textContent = "\u00d7";
      rm.addEventListener("click", (e) => {
        e.stopPropagation();
        removeCpl(idx);
      });
      tab.appendChild(rm);
    }
    tab.addEventListener("click", () => switchCpl(idx));
    container.appendChild(tab);
  });
}

function switchCpl(idx) {
  if (idx < 0 || idx >= project.compositions.length) return;
  project.activeComposition = idx;
  renderCplTabs();
  showActiveTimeline();
  // Update properties panel content kind
  const cpl = project.compositions[idx];
  const kindEl = document.getElementById("prop-content-kind");
  if (kindEl && cpl.contentKind) kindEl.value = cpl.contentKind;
}

function removeCpl(idx) {
  if (project.compositions.length <= 1) return;
  project.compositions.splice(idx, 1);
  if (project.activeComposition >= project.compositions.length) {
    project.activeComposition = project.compositions.length - 1;
  }
  renderCplTabs();
  showActiveTimeline();
}

document.getElementById("add-cpl")?.addEventListener("click", async () => {
  const name = await askForText({
    title: "New composition",
    label: "Composition name",
    value: `CPL ${nextCplId}`,
  });
  if (!name) return;
  project.compositions.push({
    id: nextCplId++,
    name: name,
    contentKind: "feature",
    timeline: emptyTimeline(DEFAULT_TIMELINE_FPS),
  });
  switchCpl(project.compositions.length - 1);
});

// Sync content kind changes to active composition
document.getElementById("prop-content-kind")?.addEventListener("change", (e) => {
  const cpl = project.compositions[project.activeComposition];
  if (cpl) cpl.contentKind = e.target.value;
});

// Initial render
renderCplTabs();

// === Output directory ===
async function defaultOutputFolder() {
  return getPrefs().outputDir || await documentsOrHomeDir();
}

function setOutputFolder(folder) {
  document.getElementById("prop-output").value = folder;
  refreshDiskSpace();
}

document.getElementById("browse-output")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) setOutputFolder(dir);
});

// === Open existing DCP ===
async function openDcp(dir) {
  let cpls;
  try {
    cpls = await invoke('list_cpls', { dcpDir: dir });
  } catch (error) {
    setStatus(`Open failed: ${error}`);
    return;
  }

  const name = dir.split(/[/\\]/).pop();
  project.title = name;
  document.getElementById("prop-title").value = name;
  setStatus(`Opened: ${dir}`);
  openedPackage = dir;
  selectPreview("package", dir);
  if (isPreviewVisible()) previewPackage(dir);

  // Load timeline from the first CPL found
  if (cpls && cpls.length > 0) {
    const cplPath = dir + '/' + cpls[0].file_path;
    loadTimelineFromCpl(cplPath);
  }
  switchView("reels");
}

document.getElementById("btn-open-dcp")?.addEventListener("click", async () => {
  const dir = await open({ directory: true, defaultPath: finishedBuild?.packagePath });
  if (dir) openDcp(dir);
});

// === Build DCP ===
let currentJobId = null;
let paused = false;

document.getElementById("prop-browse-key-out")?.addEventListener("click", async () => {
  const file = await save({
    defaultPath: "dcp.keys.json",
    filters: [{ name: "Keys", extensions: ["json"] }],
  });
  if (file) document.getElementById("prop-key-out").value = file;
});

document.getElementById("prop-browse-right-eye")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Video', extensions: ['mp4','mkv','mov','avi','mxf','webm'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) document.getElementById("prop-right-eye").value = path;
});

document.getElementById("prop-browse-atmos")?.addEventListener("click", async () => {
  const path = await open({ directory: false, multiple: false });
  if (path) document.getElementById("prop-atmos").value = path;
});

// === Delivery profiles ===
// A profile fills the panel controls when it is picked. Whatever is in the
// controls at build time wins, so editing a field afterwards overrides the
// profile, and the edited field drops out of the "set by" hint.
const PROFILE_DRIVEN_FIELDS = [
  ["standard", "prop-standard", "standard"],
  ["resolution", "prop-resolution", "resolution"],
  ["framerate", "prop-framerate", "frame rate"],
  ["bandwidth", "prop-bandwidth", "bandwidth"],
  ["content_kind", "prop-content-kind", "content kind"],
];

let profileSettings = [];

function updateProfileHint(profileName, drivenLabels) {
  const hint = document.getElementById("prop-profile-hint");
  if (!hint) return;
  hint.textContent = drivenLabels.length
    ? `Set by ${profileName}: ${drivenLabels.join(", ")}. Edit any field to override it.`
    : "";
}

function applyProfile(profileName) {
  clearProfileDriven();
  const savedPreset = savedPresetNamed(profileName);
  if (savedPreset) {
    applySavedPreset(savedPreset);
    return;
  }
  const driven = [];
  const profile = profileSettings.find((p) => p.name === profileName);
  if (!profile) {
    updateProfileHint("", driven);
    return;
  }
  for (const [key, elementId, label] of PROFILE_DRIVEN_FIELDS) {
    const value = profile[key];
    const element = document.getElementById(elementId);
    if (value === null || value === undefined || !element) continue;
    element.value = value;
    element.classList.remove("detected");
    element.classList.add("profile-driven");
    driven.push(label);
  }
  updateProfileHint(profileName, driven);
  setStatus(`Profile ${profileName}: ${profile.description}`);
  refreshPicturePlacement();
  refreshPullUpHint();
}

(async () => {
  const select = document.getElementById("prop-profile");
  if (!select) return;
  try {
    profileSettings = await invoke("list_profiles");
  } catch (e) {
    console.warn("[main] Could not load delivery profiles:", e);
    return;
  }
  for (const profile of profileSettings) {
    const option = document.createElement("option");
    option.value = profile.name;
    option.textContent = `${profile.name} — ${profile.description}`;
    select.appendChild(option);
  }
  select.addEventListener("change", (e) => applyProfile(e.target.value));
  initPresets({
    select,
    hint: document.getElementById("prop-profile-hint"),
    setStatus,
    fillAudioMap,
    audioMapSpec,
    afterApply: () => {
      refreshPreviewCrop();
      refreshPackageNamePreview();
      refreshPicturePlacement();
      refreshPullUpHint();
    },
  });
})();

// === Values detected from the source ===
// [form key, control id] of the controls a probe of the first video sets
const DETECTED_FIELDS = [
  ["framerate", "prop-framerate"],
  ["sourceColourspace", "prop-source-colourspace"],
];
const resolutionSelect = document.getElementById("prop-resolution");
const autoResolutionOption = resolutionSelect.querySelector('option[value="auto"]');
const UNRESOLVED_AUTO_RESOLUTION_LABEL = autoResolutionOption.textContent;
const detectedHint = document.getElementById("prop-detected-hint");
const userEditedFieldIds = new Set();

function detectableElements() {
  return [resolutionSelect, ...DETECTED_FIELDS.map(([, elementId]) => document.getElementById(elementId))];
}

function probeMayFillField(key, element) {
  return probeMayFill({
    detected: element.classList.contains("detected"),
    profileDriven: element.classList.contains("profile-driven"),
    edited: userEditedFieldIds.has(element.id),
    atDefault: element.value === buildPanelDefaults[key],
  });
}

async function showDetectedValues(info) {
  const framerateOptions = [...document.getElementById("prop-framerate").options].map((option) => option.value);
  const colour = await invoke("declared_source_colourspace", {
    primaries: info.colorPrimaries ?? null,
    matrix: info.colorSpace ?? null,
    transfer: info.colorTransfer ?? null,
  });
  const detected = detectedValues(info, framerateOptions, colour);
  for (const [key, elementId] of DETECTED_FIELDS) {
    const element = document.getElementById(elementId);
    if (!probeMayFillField(key, element)) continue;
    element.value = detected[key] ?? buildPanelDefaults[key];
    element.classList.toggle("detected", detected[key] !== null);
  }
  detectedHint.textContent = detected.hint;
  detectedHint.hidden = false;
  refreshPicturePlacement();
  refreshPullUpHint();
  const resolvesFromSource = resolutionSelect.value === "auto" && probeMayFillField("resolution", resolutionSelect);
  resolutionSelect.classList.toggle("detected", resolvesFromSource);
}

function clearDetectedValues() {
  for (const element of detectableElements()) element.classList.remove("detected");
  userEditedFieldIds.clear();
  autoResolutionOption.textContent = UNRESOLVED_AUTO_RESOLUTION_LABEL;
  detectedHint.hidden = true;
}

for (const element of detectableElements()) {
  element.addEventListener("input", () => {
    element.classList.remove("detected");
    userEditedFieldIds.add(element.id);
  });
}

document.getElementById("prop-browse-versions")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Versions manifest', extensions: ['json'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) document.getElementById("prop-versions").value = path;
});

document.getElementById("prop-browse-sign-language-video")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Video', extensions: ['mp4','mkv','mov','avi','mxf','webm'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) document.getElementById("prop-sign-language-video").value = path;
});

document.getElementById("prop-browse-hdr-lut")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: '3D LUT', extensions: ['cube','3dl','csp','dat','m3d'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) document.getElementById("prop-hdr-lut").value = path;
});

document.getElementById("prop-browse-burn-subtitle")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Subtitles', extensions: TIMED_TEXT_EXTENSIONS },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (!path) return;
  document.getElementById("prop-burn-subtitle").value = path;
  refreshPackageNamePreview();
});

document.getElementById("prop-browse-burn-subtitle-font")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Fonts', extensions: ['ttf','otf','ttc'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) document.getElementById("prop-burn-subtitle-font").value = path;
});

document.getElementById("prop-browse-subtitle-font")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Fonts', extensions: ['ttf','otf'] },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) document.getElementById("prop-subtitle-font").value = path;
});

document.getElementById("prop-browse-ccap")?.addEventListener("click", async () => {
  const path = await open({
    directory: false, multiple: false,
    filters: [
      { name: 'Captions', extensions: TIMED_TEXT_EXTENSIONS },
      { name: 'All', extensions: ['*'] }
    ]
  });
  if (path) document.getElementById("prop-ccap").value = path;
});

// === Markers ===

const markerLabelsRequest = invoke("marker_labels");
let markerNextId = 1;
const markerRows = [];

function markerRowElement(markerRow, labels) {
  const element = document.createElement("div");
  element.className = "field-row marker-row";
  element.dataset.id = markerRow.id;
  element.innerHTML = `
    <div class="prop-field">
      <label>Marker</label>
      <select class="marker-label"></select>
    </div>
    <div class="prop-field">
      <label>Position</label>
      <input type="text" class="marker-position" placeholder="frames or HH:MM:SS:FF">
    </div>
    <button class="btn-sm marker-from-player" type="button">Set from player</button>
    <button class="btn-sm marker-remove" type="button" title="Remove marker">✕</button>
  `;
  const select = element.querySelector(".marker-label");
  for (const label of labels) {
    const option = document.createElement("option");
    option.value = label;
    option.textContent = label;
    select.appendChild(option);
  }
  select.value = markerRow.label;
  element.querySelector(".marker-position").value = markerRow.position;
  applyMarkerFromPlayerState(element.querySelector(".marker-from-player"));
  return element;
}

function markerFromPlayerBlocker() {
  const timelinePicturePaths = activeTimeline().clips.map((clip) => assetPath(clip.picture));
  return markerFromPlayerUnavailable({ timelinePicturePaths, shownPath: previewShownPath });
}

function applyMarkerFromPlayerState(button, blocker = markerFromPlayerBlocker()) {
  button.disabled = blocker !== null;
  button.title = blocker ?? "Write the preview's current frame into this marker";
}

function refreshMarkerFromPlayerButtons() {
  const blocker = markerFromPlayerBlocker();
  document.querySelectorAll("#prop-markers .marker-from-player").forEach(button => applyMarkerFromPlayerState(button, blocker));
}

function fieldFrames(id, label, editRate) {
  try {
    return durationFrames(document.getElementById(id)?.value || "", editRate);
  } catch (e) {
    throw new Error(`${label}: ${e.message}`);
  }
}

// the trim fields only reach a timeline of one clip, and only where the clip keeps its whole source
function clipTrimFrames(timeline, clip, editRate) {
  if (clip.still) return { trimStartFrames: 0, trimEndFrames: 0 };
  const tailFrames = clip.frames - clip.outFrame;
  const oneClip = timeline.clips.length === 1;
  return {
    trimStartFrames: clip.inFrame > 0 || !oneClip ? clip.inFrame : fieldFrames("prop-trim-start", "Trim start", editRate),
    trimEndFrames: tailFrames > 0 || !oneClip ? tailFrames : fieldFrames("prop-trim-end", "Trim end", editRate),
  };
}

async function compositionTimecodeAtPlayer() {
  const blocker = markerFromPlayerBlocker();
  if (blocker) throw new Error(blocker);
  const timeline = activeTimeline();
  const clipIndex = clipIndexShowing(previewShownPath, previewedClipIndex);
  const clip = timeline.clips[clipIndex];
  const [positionSeconds, durationSeconds, source] = await Promise.all([
    invoke("preview_get_position"),
    invoke("preview_get_duration"),
    probeVideo(assetPath(clip.picture)),
  ]);
  const editRate = timelineEditRate();
  const frameInClip = compositionFrameAt({
    positionSeconds,
    durationSeconds,
    sourceRate: source?.fps,
    editRate,
    ...clipTrimFrames(timeline, clip, editRate),
    padHeadFrames: fieldFrames("prop-pad-head", "Head padding", editRate),
  });
  return markerTimecode(timelineFrameAtSourceFrame(timeline, clipIndex, clip.inFrame) + frameInClip, editRate);
}

async function setMarkerFromPlayer(element) {
  const markerRow = markerRows.find(r => r.id === parseInt(element.dataset.id));
  try {
    markerRow.position = await compositionTimecodeAtPlayer();
  } catch (e) {
    tauriMessage(String(e.message ?? e), { title: "Marker not set", kind: "warning" });
    return;
  }
  element.querySelector(".marker-position").value = markerRow.position;
  setStatus(`${markerRow.label} set to ${markerRow.position}`);
}

document.getElementById("prop-add-marker")?.addEventListener("click", async () => {
  const labels = await markerLabelsRequest;
  const markerRow = { id: markerNextId++, label: labels[0], position: "" };
  markerRows.push(markerRow);
  document.getElementById("prop-markers").appendChild(markerRowElement(markerRow, labels));
});

document.getElementById("prop-markers")?.addEventListener("input", (e) => {
  const element = e.target.closest(".marker-row");
  const markerRow = markerRows.find(r => r.id === parseInt(element?.dataset.id));
  if (!markerRow) return;
  if (e.target.classList.contains("marker-label")) markerRow.label = e.target.value;
  if (e.target.classList.contains("marker-position")) markerRow.position = e.target.value;
});

document.getElementById("prop-markers")?.addEventListener("click", (e) => {
  if (e.target.classList.contains("marker-from-player")) {
    setMarkerFromPlayer(e.target.closest(".marker-row"));
    return;
  }
  if (!e.target.classList.contains("marker-remove")) return;
  const element = e.target.closest(".marker-row");
  const index = markerRows.findIndex(r => r.id === parseInt(element.dataset.id));
  markerRows.splice(index, 1);
  element.remove();
});

// === ISDCF naming and metadata ===

const ratings = [];

function renderRatingRows(list, rows) {
  list.innerHTML = rows.map(rating => `
    <div class="field-row rating-row" data-id="${rating.id}">
      <div class="prop-field">
        <label>Agency (URI)</label>
        <input type="text" class="rating-agency" value="${escapeHtml(rating.agency)}" placeholder="http://www.mpaa.org/2003-ratings">
      </div>
      <div class="prop-field">
        <label>Label</label>
        <input type="text" class="rating-label" value="${escapeHtml(rating.label)}" placeholder="PG-13">
      </div>
      <button class="btn-sm rating-remove" type="button" title="Remove rating">✕</button>
    </div>
  `).join("");
}

function wireRatingRows({ listId, addButtonId, rows, onChange }) {
  const list = document.getElementById(listId);
  const redraw = () => {
    renderRatingRows(list, rows);
    onChange();
  };
  document.getElementById(addButtonId).addEventListener("click", () => {
    rows.push({ id: nextRatingRowId(rows), agency: "", label: "" });
    redraw();
  });
  // An edit must not re-render or the field being typed into loses focus.
  list.addEventListener("input", (e) => {
    const row = e.target.closest(".rating-row");
    const rating = rows.find(r => r.id === parseInt(row?.dataset.id));
    if (!rating) return;
    if (e.target.classList.contains("rating-agency")) rating.agency = e.target.value;
    if (e.target.classList.contains("rating-label")) rating.label = e.target.value;
    onChange();
  });
  list.addEventListener("click", (e) => {
    if (!e.target.classList.contains("rating-remove")) return;
    const row = e.target.closest(".rating-row");
    const index = rows.findIndex(r => r.id === parseInt(row?.dataset.id));
    if (index < 0) return;
    rows.splice(index, 1);
    redraw();
  });
  return redraw;
}

const renderRatings = wireRatingRows({
  listId: "prop-rating-list",
  addButtonId: "prop-add-rating",
  rows: ratings,
  onChange: refreshPackageNamePreview,
});

function namingMetadata() {
  return {
    audioLanguage: document.getElementById("prop-audio-language")?.value || null,
    studio: document.getElementById("prop-studio")?.value || null,
    territoryType: document.getElementById("prop-territory-type")?.value || "specific",
    contentVersions: document.getElementById("prop-content-versions")?.value || null,
    ratings: filledRatings(ratings),
    tempVersion: document.getElementById("prop-temp-version")?.checked || false,
    preRelease: document.getElementById("prop-pre-release")?.checked || false,
    redBand: document.getElementById("prop-red-band")?.checked || false,
    twoDVersionOfThreeD: document.getElementById("prop-two-d-version-of-three-d")?.checked || false,
    versionFile: document.getElementById("prop-version-file")?.checked || false,
    isdcfNaming: document.getElementById("prop-isdcf-naming").checked,
  };
}

function compositionMetadata() {
  const text = (id) => document.getElementById(id)?.value?.trim() || null;
  const luminance = text("prop-luminance");
  return {
    versionNumber: text("prop-version-number"),
    chain: text("prop-chain"),
    distributor: text("prop-distributor"),
    facility: text("prop-facility-name"),
    luminance: luminance && `${luminance} ${document.getElementById("prop-luminance-units").value}`,
  };
}

// Everything the built name reads, so the preview and the build agree.
function isdcfNameRequest() {
  const timeline = activeTimeline();
  const firstClip = firstBaseClip(timeline)?.clip;
  const firstPicture = firstClip ? assetById(firstClip.picture) : null;
  return {
    title: document.getElementById("prop-title")?.value?.trim() || "",
    standard: document.getElementById("prop-standard")?.value || "smpte",
    resolution: document.getElementById("prop-resolution")?.value || "auto",
    framerate: document.getElementById("prop-framerate")?.value || String(DEFAULT_FRAMERATE),
    contentKind: document.getElementById("prop-content-kind")?.value || "feature",
    videoPath: firstPicture?.path || null,
    ...soundSource(firstSoundAsset(timeline, assetById)),
    audioMap: audioMapSpec(),
    upmix: document.getElementById("prop-upmix")?.value || "none",
    subtitle: firstSubtitleAsset(timeline, assetById)?.path || null,
    subtitleLanguage: document.getElementById("prop-subtitle-language")?.value || "en",
    additionalSubtitleLanguages: document.getElementById("prop-additional-subtitle-languages")?.value || "",
    burnSubtitle: document.getElementById("prop-burn-subtitle")?.value || null,
    subtitlesBurntIn: document.getElementById("prop-subtitles-burnt-in")?.checked || false,
    ccap: document.getElementById("prop-ccap")?.value || null,
    ccapLanguage: document.getElementById("prop-ccap-language")?.value || "en",
    rightEye: document.getElementById("prop-right-eye")?.value || null,
    atmos: document.getElementById("prop-atmos")?.value || null,
    facility: getPrefs().facility || null,
    compositionMetadata: compositionMetadata(),
    naming: namingMetadata(),
    sourceWidth: firstPicture?.width || null,
    sourceHeight: firstPicture?.height || null,
    sourcePixelAspect: firstPicture?.pixelAspect || null,
    sourceFps: firstPicture?.fps || null,
    cropLeft: parseInt(document.getElementById("prop-crop-left")?.value) || 0,
    cropRight: parseInt(document.getElementById("prop-crop-right")?.value) || 0,
    cropTop: parseInt(document.getElementById("prop-crop-top")?.value) || 0,
    cropBottom: parseInt(document.getElementById("prop-crop-bottom")?.value) || 0,
    rotate: document.getElementById("prop-rotate")?.value || "none",
    timeline: builtTimelineWire(timeline, assetById),
  };
}

let packageNamePreviewGeneration = 0;

async function refreshPackageNamePreview() {
  const isdcfPreview = document.getElementById("prop-isdcf-preview");
  const folderHint = document.getElementById("prop-output-folder-hint");
  const folderPreview = document.getElementById("prop-output-folder-preview");
  if (!isdcfPreview || !folderHint || !folderPreview) return;
  const generation = ++packageNamePreviewGeneration;
  const request = isdcfNameRequest();
  document.getElementById("prop-isdcf-name").hidden = !request.naming.isdcfNaming || !request.title;
  folderHint.hidden = Boolean(request.title);
  folderPreview.hidden = !request.title;
  if (!request.title) return;
  try {
    const name = await invoke("package_name_preview", { request });
    if (generation !== packageNamePreviewGeneration) return;
    isdcfPreview.textContent = "ISDCF name: " + name.title;
    folderPreview.textContent = "The DCP is written to a new folder inside this one: " + name.folderName;
  } catch (e) {
    if (generation !== packageNamePreviewGeneration) return;
    isdcfPreview.textContent = String(e);
    folderPreview.textContent = String(e);
  }
}

const PACKAGE_NAME_PREVIEW_CONTROLS = [
  "prop-title", "prop-isdcf-naming", "prop-content-kind", "prop-standard", "prop-resolution", "prop-framerate",
  "prop-subtitle-language", "prop-additional-subtitle-languages", "prop-subtitles-burnt-in", "prop-ccap-language",
  "prop-audio-language", "prop-studio",
  "prop-territory-type", "prop-content-versions", "prop-temp-version", "prop-pre-release",
  "prop-red-band", "prop-two-d-version-of-three-d", "prop-version-file",
  "prop-crop-left", "prop-crop-right", "prop-crop-top", "prop-crop-bottom", "prop-rotate",
  "prop-audio-map", "prop-upmix",
  "prop-version-number", "prop-chain", "prop-facility-name", "prop-luminance", "prop-luminance-units",
];
for (const id of PACKAGE_NAME_PREVIEW_CONTROLS) {
  document.getElementById(id)?.addEventListener("input", refreshPackageNamePreview);
}

document.getElementById("prop-copy-isdcf-name").addEventListener("click", async () => {
  let name;
  try {
    name = await invoke("package_name_preview", { request: isdcfNameRequest() });
  } catch (e) {
    tauriMessage(String(e), { title: "Copy as title failed", kind: "error" });
    return;
  }
  document.getElementById("prop-isdcf-naming").checked = false;
  setProjectTitle(name.title);
});

document.getElementById("prop-isdcf-naming").addEventListener("change", (e) => {
  if (!e.target.checked) return;
  const title = document.getElementById("prop-title").value;
  setProjectTitle(title.split("_")[0]);
});

renderRatings();

// Build and Measure both send this request
function currentJobRequest() {
  return jobRequestFor(activeTimeline(), {
    title: document.getElementById("prop-title")?.value?.trim() || "",
    output: document.getElementById("prop-output")?.value || "",
    encrypt: document.getElementById("prop-encrypt")?.checked || false,
    keyOut: document.getElementById("prop-key-out")?.value || "",
  });
}

function jobRequestFor(timeline, packageFields) {
  const panelRequest = jobRequest(packageFields);
  return { ...panelRequest, ...timelineRequestFields(timeline, assetById, panelRequest) };
}

// the picture, sound and subtitle are left for the timeline to fill
function jobRequest({ title, output, encrypt, keyOut }) {
  return {
    videoPath: "",
    title,
    outputDir: output,
    audioPath: null,
    validate: document.getElementById("prop-validate")?.checked ?? true,
    standard: document.getElementById("prop-standard")?.value || "smpte",
    resolution: document.getElementById("prop-resolution")?.value || "auto",
    framerate: document.getElementById("prop-framerate")?.value || String(DEFAULT_FRAMERATE),
    bandwidth: parseInt(document.getElementById("prop-bandwidth")?.value) || DEFAULT_BANDWIDTH_MBPS,
    qualityPsnr: parseFloat(document.getElementById("prop-quality-psnr")?.value) || null,
    contentKind: document.getElementById("prop-content-kind")?.value || "feature",
    encrypt,
    keyOut: keyOut || null,
    signingCert: document.getElementById("set-signing-cert")?.value || null,
    signingKey: document.getElementById("set-signing-key")?.value || null,
    signingChain: signingChainFrom(getPrefs()),
    rightEye: document.getElementById("prop-right-eye")?.value || null,
    atmos: document.getElementById("prop-atmos")?.value || null,
    subtitle: null,
    subtitleLanguage: document.getElementById("prop-subtitle-language")?.value || "en",
    additionalSubtitleLanguages: document.getElementById("prop-additional-subtitle-languages")?.value || "",
    subtitleFontSize: document.getElementById("prop-subtitle-font-size")?.value || null,
    subtitleColour: document.getElementById("prop-subtitle-colour")?.value || null,
    subtitleEffect: document.getElementById("prop-subtitle-effect")?.value || null,
    subtitleEffectColour: document.getElementById("prop-subtitle-effect-colour")?.value || null,
    subtitleFadeUp: document.getElementById("prop-subtitle-fade-up")?.value || null,
    subtitleFadeDown: document.getElementById("prop-subtitle-fade-down")?.value || null,
    subtitleHalign: document.getElementById("prop-subtitle-halign")?.value || null,
    subtitleValign: document.getElementById("prop-subtitle-valign")?.value || null,
    subtitleVposition: document.getElementById("prop-subtitle-vposition")?.value || null,
    subtitleZposition: document.getElementById("prop-subtitle-zposition")?.value || null,
    subtitleRtl: document.getElementById("prop-subtitle-rtl")?.value || null,
    subtitleWrap: document.getElementById("prop-subtitle-wrap")?.value || null,
    subtitleFont: document.getElementById("prop-subtitle-font")?.value || null,
    subtitleNoSubset: document.getElementById("prop-subtitle-no-subset")?.checked || false,
    burnSubtitle: document.getElementById("prop-burn-subtitle")?.value || null,
    subtitlesBurntIn: document.getElementById("prop-subtitles-burnt-in")?.checked || false,
    burnSubtitleFont: document.getElementById("prop-burn-subtitle-font")?.value || null,
    burnFontSize: document.getElementById("prop-burn-font-size")?.value || null,
    burnColour: document.getElementById("prop-burn-colour")?.value || null,
    burnEffect: document.getElementById("prop-burn-effect")?.value || null,
    burnEffectColour: document.getElementById("prop-burn-effect-colour")?.value || null,
    burnOutlineWidth: document.getElementById("prop-burn-outline-width")?.value || null,
    burnLineHeight: document.getElementById("prop-burn-line-height")?.value || null,
    burnMargin: document.getElementById("prop-burn-margin")?.value || null,
    burnFadeUp: document.getElementById("prop-burn-fade-up")?.value || null,
    burnFadeDown: document.getElementById("prop-burn-fade-down")?.value || null,
    ccap: document.getElementById("prop-ccap")?.value || null,
    ccapLanguage: document.getElementById("prop-ccap-language")?.value || "en",
    loudnessTarget: document.getElementById("prop-loudness")?.value || null,
    truePeakCeiling: parseFloat(document.getElementById("prop-true-peak")?.value) || null,
    audioGainDb: optionalNumber(document.getElementById("prop-audio-gain")?.value),
    audioFadeInSeconds: parseFloat(document.getElementById("prop-audio-fade-in")?.value) || null,
    audioFadeOutSeconds: parseFloat(document.getElementById("prop-audio-fade-out")?.value) || null,
    audioChannelFiles: null,
    audioMap: audioMapSpec(),
    audioInputOrder: document.getElementById("prop-audio-input-order")?.value || "dcp",
    audioChannels: parseInt(document.getElementById("prop-audio-channels")?.value) || null,
    signLanguageVideo: document.getElementById("prop-sign-language-video")?.value || null,
    signLanguageTag: document.getElementById("prop-sign-language-tag")?.value || null,
    padHead: document.getElementById("prop-pad-head")?.value || null,
    padTail: document.getElementById("prop-pad-tail")?.value || null,
    padColor: document.getElementById("prop-pad-color")?.value || null,
    audioDelayMs: parseInt(document.getElementById("prop-audio-delay")?.value) || 0,
    trimStart: document.getElementById("prop-trim-start")?.value || null,
    trimEnd: document.getElementById("prop-trim-end")?.value || null,
    stillLength: document.getElementById("prop-still-length")?.value || null,
    videoFadeInSeconds: parseFloat(document.getElementById("prop-video-fade-in")?.value) || null,
    videoFadeOutSeconds: parseFloat(document.getElementById("prop-video-fade-out")?.value) || null,
    sourceColourspace: document.getElementById("prop-source-colourspace")?.value || "rec709",
    cropLeft: parseInt(document.getElementById("prop-crop-left")?.value) || 0,
    cropRight: parseInt(document.getElementById("prop-crop-right")?.value) || 0,
    cropTop: parseInt(document.getElementById("prop-crop-top")?.value) || 0,
    cropBottom: parseInt(document.getElementById("prop-crop-bottom")?.value) || 0,
    fillCrop: document.getElementById("prop-fill-crop")?.checked || false,
    deinterlace: document.getElementById("prop-deinterlace")?.checked || false,
    denoise: document.getElementById("prop-denoise")?.checked || false,
    rotate: document.getElementById("prop-rotate")?.value || "none",
    flip: document.getElementById("prop-flip")?.value || "none",
    pictureScalePercent: optionalNumber(document.getElementById("prop-picture-scale")?.value),
    pictureOffsetX: parseInt(document.getElementById("prop-picture-offset-x")?.value) || 0,
    pictureOffsetY: parseInt(document.getElementById("prop-picture-offset-y")?.value) || 0,
    upmix: document.getElementById("prop-upmix")?.value || "none",
    reelLengthMinutes: parseInt(document.getElementById("prop-reel-length")?.value) || 0,
    splitAt: document.getElementById("prop-split-at")?.value || null,
    splitChapters: document.getElementById("prop-split-chapters")?.checked || false,
    versions: document.getElementById("prop-versions")?.value || null,
    markers: markerSpecs(markerRows),
    hdrDci: document.getElementById("prop-hdr-dci")?.checked || false,
    hdrSource: document.getElementById("prop-hdr-source")?.value || "auto",
    hdrPeakNits: parseFloat(document.getElementById("prop-hdr-peak-nits")?.value) || null,
    hdrToDciLut: document.getElementById("prop-hdr-lut")?.value || null,
    hdrAlreadyPq: document.getElementById("prop-hdr-already-pq")?.checked || false,
    allowGenericHdrTonemap: document.getElementById("prop-hdr-generic-tonemap")?.checked || false,
    facility: getPrefs().facility || null,
    naming: namingMetadata(),
    compositionMetadata: compositionMetadata(),
    headItems: joinedItems.head,
    tailItems: joinedItems.tail,
  };
}

initLoudnessPanel({
  measureSound: (onProgress) => invoke("measure_sound", { request: currentJobRequest(), progress: new Channel(onProgress) }),
  soundMissing: () => {
    const timeline = activeTimeline();
    if (timeline.clips.length === 0 && !firstSoundAsset(timeline, assetById)) return "Import a video or sound asset first";
    return null;
  },
});

document.getElementById("btn-build")?.addEventListener("click", async () => {
  let title = document.getElementById("prop-title")?.value?.trim();
  if (!title) { tauriMessage("Enter a project title in Properties"); return; }
  // builds are tracked by the Properties title, result.title can differ
  const buildTitle = title;
  if (buildsInFlight.buildInFlight(buildTitle)) {
    tauriMessage(`A build titled "${buildTitle}" is already queued or running. A different title queues another build.`);
    return;
  }
  const anotherBuildInFlight = buildsInFlight.anyBuildInFlight();

  if (activeTimeline().clips.length === 0) { tauriMessage("Import a video asset first"); return; }
  if (activeTimeline().clips.some(clipUnprobed)) {
    try {
      await probeUnprobedClips();
    } catch (error) {
      tauriMessage(error.message, { title: "Build failed", kind: "error" });
      return;
    }
  }
  const gainProblem = audioMapGainProblem();
  if (gainProblem) { tauriMessage(gainProblem); return; }

  const encrypt = document.getElementById("prop-encrypt")?.checked || false;
  const keyOut = document.getElementById("prop-key-out")?.value || "";
  if (encrypt && !keyOut) {
    tauriMessage("Encryption is on: choose a Key Output File in Properties. It holds the plaintext content keys, keep it secret and outside the DCP.");
    return;
  }

  const outputEl = document.getElementById("prop-output");
  let output = outputEl?.value || await defaultOutputFolder();
  if (outputEl) outputEl.value = output;

  // Show progress
  const progressSection = document.getElementById("progress-section");
  const progressBar = document.getElementById("progress-bar");
  const stageEl = document.getElementById("progress-stage");
  const statsEl = document.getElementById("progress-stats");
  if (!anotherBuildInFlight) {
    progressSection.style.display = "flex";
    progressBar.removeAttribute("value");
    stageEl.textContent = "Checking build settings…";
    statsEl.textContent = "";
    paused = false;
    resetStatusBar();
    setStatus("Preparing DCP build…");
  }
  let projectRecordPath = null;
  let jobId = null;
  let requestText = null;

  const unlisten = await listen("pipeline-progress", (event) => {
    const p = event.payload;
    if (p.job_id !== jobId) return;
    currentJobId = p.job_id;

    const display = progressDisplay(p);
    if (display.percent === null) progressBar.removeAttribute("value");
    else progressBar.value = display.percent;
    stageEl.textContent = display.stage;
    statsEl.textContent = display.stats;
    setTitleProgress(display.percent, p.stage);

    if (p.stage === "done") {
      setStatus("Build complete");
      setTitleProgress(-1);
      notifyBuildComplete(true, title);
      if (projectRecordPath) addRecentProject(projectRecordPath, title);
      showPostBuildActions(output);
      finishedBuild = { requestText, packagePath: output };
      rememberFinishedBuild(FINISHED_BUILDS_KEY, output, requestText);
      endBuild(buildTitle);
      unlisten();
      unlistenVal();
    } else if (p.stage === "cancelled") {
      setStatus("Cancelled");
      stageEl.textContent = "Cancelled";
      setTitleProgress(-1);
      endBuild(buildTitle);
      unlisten();
      unlistenVal();
    } else if (p.stage === "error") {
      setStatus("Build failed: " + p.message);
      setTitleProgress(-1);
      notifyBuildComplete(false, title);
      tauriMessage(p.message, { title: "Build failed", kind: "error" });
      endBuild(buildTitle);
      unlisten();
      unlistenVal();
    }
  });

  const unlistenVal = await listen("validation-result", (event) => {
    const v = event.payload;
    if (v.job_id !== jobId) return;
    lastValidation = v;
    const validEl = document.getElementById("status-validation");
    validEl.title = "Click for details";
    if (v.valid) {
      validEl.textContent = "✓ Valid";
      validEl.style.color = "#34d399";
    } else {
      validEl.textContent = `✗ ${(v.errors||[]).length} errors`;
      validEl.style.color = "#ff6b6b";
    }
  });

  try {
    beginBuild(buildTitle);
    const request = currentJobRequest();
    requestText = JSON.stringify(request);
    const submit = (hintsAccepted) => invoke("submit_job", { request: { ...request, hintsAccepted } });
    let result = await submit(!getPrefs().showHintsBeforeBuild);
    if (result.jobId === null) {
      if (!await showHintsDialog(result.hints)) {
        if (!anotherBuildInFlight) {
          progressSection.style.display = "none";
          setStatus("Build cancelled");
        }
        endBuild(buildTitle);
        unlisten();
        unlistenVal();
        return;
      }
      result = await submit(true);
    }
    title = result.title;
    output = result.outputDir;
    submittedPackage = output;
    jobId = result.jobId;
    if (anotherBuildInFlight) {
      setStatus(`Queued "${buildTitle}" behind the running build`);
    } else {
      currentJobId = jobId;
      stageEl.textContent = "Preparing picture encode…";
      setStatus("Building DCP...");
    }
    projectRecordPath = await saveProjectBesidePackage(output);
  } catch (e) {
    if (!anotherBuildInFlight) {
      stageEl.textContent = "Failed";
      setStatus("Error: " + e);
    }
    tauriMessage(String(e), { title: "Build failed", kind: "error" });
    endBuild(buildTitle);
    unlisten();
    unlistenVal();
  }
});

// Cancel button in progress bar
document.getElementById("progress-cancel")?.addEventListener("click", async () => {
  if (currentJobId) {
    await invoke("cancel_job", { jobId: currentJobId });
    setStatus("Cancelled");
  }
});

// === Preview ===
const CROP_SIDES = ["left", "right", "top", "bottom"];

// A preview opened while an earlier one's subtitles are still converting must
// not be given those tracks.
let previewGeneration = 0;
let previewShowsJobPicture = false;
// the package last opened, which the Preview button plays when no picture is imported
let openedPackage = null;
// the package folder of the last build submitted
let submittedPackage = null;

// the row picked in the asset list or the recent list
let selectedPreview = null;

// what the preview panel holds
let previewShownPath = null;
let previewPlaybackEnded = false;
// the last package the preview loaded, from Recent, the playlist or Open DCP
let previewedPackage = null;
// the package directory named like the open project file, when it exists
let packageBesideProject = null;

function selectPreview(kind, path) {
  selectedPreview = { kind, path };
  applyPreviewSelection();
  updateToolbarState();
}

function clearPreviewSelection() {
  selectedPreview = null;
  applyPreviewSelection();
  updateToolbarState();
}

// both lists rebuild their rows from innerHTML
function applyPreviewSelection() {
  const selectedAssetId = selectedPreview?.kind === "source"
    ? project.assets.find(a => a.path === selectedPreview.path)?.id
    : null;
  document.querySelectorAll("#asset-list .asset-item").forEach(el => {
    el.classList.toggle("selected", parseInt(el.dataset.assetId) === selectedAssetId);
  });
  document.querySelectorAll("#recent-list .recent-item").forEach(el => {
    const isSelected = selectedPreview?.kind === "package" && el.dataset.packagePath === selectedPreview.path;
    el.classList.toggle("selected", isSelected);
  });
}

// the package this project built, or the one named like the project file beside it
function projectPackage() {
  return finishedBuild?.packagePath ?? packageBesideProject;
}

function previewShowsProjectPackage() {
  return previewShownPath !== null && previewShownPath === projectPackage();
}

function previewTargetInput() {
  return { selectedPreview, builtPackage: projectPackage() };
}

function previewCurrentTarget() {
  const target = previewTarget(previewTargetInput());
  if (!target) return;
  if (target.kind === PREVIEW_KIND_SOURCE) previewSource(target.path);
  else previewPackage(target.path);
}

function previewSource(path) {
  const clipIndex = clipIndexShowing(path, null);
  const clip = clipIndex === null ? null : activeTimeline().clips[clipIndex];
  const target = sourcePreviewTarget(path, clip, playsWholeTimeline());
  if (target.kind === PREVIEW_KIND_SOURCE) {
    previewSourcePicture(path, clipIndex);
    return;
  }
  setEditorPlayhead(target.startFrame);
  playTimelineFromPlayhead();
}

document.getElementById("btn-preview")?.addEventListener("click", previewCurrentTarget);

// content keys entered this session, by the package or picture path they opened
const sessionContentKeys = new Map();

// contentKeys is null for a path that is not encrypted
async function contentKeysFor(path) {
  let encrypted;
  try {
    encrypted = await previewNeedsContentKeys(path);
  } catch (e) {
    setStatus(`Preview failed: ${e}`);
    return { cancelled: true };
  }
  if (!encrypted) return { contentKeys: null };
  const remembered = sessionContentKeys.get(path);
  if (remembered) return { contentKeys: remembered };
  const contentKeys = await askForContentKeys();
  if (!contentKeys) return { cancelled: true };
  sessionContentKeys.set(path, contentKeys);
  return { contentKeys };
}

// keys that failed to load are asked for again next time
function forgetContentKeysIfRefused(path, loaded) {
  loaded.then((worked) => {
    if (!worked) sessionContentKeys.delete(path);
  });
}

const CONTENT_KEY_FIELDS = [
  { field: "kdm", input: "content-keys-kdm", browse: "content-keys-browse-kdm" },
  { field: "recipientKey", input: "content-keys-recipient-key", browse: "content-keys-browse-recipient-key" },
  { field: "keys", input: "content-keys-keys", browse: "content-keys-browse-keys" },
];

// a recipient key without a KDM is refused
function prefillRecipientKeyBesideKdm(recipientKeyInput) {
  const input = document.getElementById(recipientKeyInput);
  input.value = prefilledRecipientKey(getPrefs(), input.value);
}

for (const { field, input, browse } of CONTENT_KEY_FIELDS) {
  document.getElementById(browse)?.addEventListener("click", async () => {
    const file = await open({ directory: false });
    if (!file) return;
    document.getElementById(input).value = file;
    if (field === "kdm") prefillRecipientKeyBesideKdm("content-keys-recipient-key");
  });
}

function askForContentKeys() {
  const dialog = document.getElementById("content-keys-dialog");
  const refusalList = document.getElementById("content-keys-refusals");
  if (!dialog || !refusalList) return Promise.resolve(null);
  for (const { input } of CONTENT_KEY_FIELDS) document.getElementById(input).value = "";
  refusalList.innerHTML = "";
  coverPreviewSurface();
  dialog.hidden = false;

  return new Promise((resolve) => {
    const playButton = document.getElementById("content-keys-play");
    const cancelButton = document.getElementById("content-keys-cancel");
    const close = (contentKeys) => {
      dialog.hidden = true;
      uncoverPreviewSurface();
      playButton.removeEventListener("click", onPlay);
      cancelButton.removeEventListener("click", onCancel);
      resolve(contentKeys);
    };
    const onPlay = () => {
      const fields = {};
      for (const { field, input } of CONTENT_KEY_FIELDS) fields[field] = document.getElementById(input).value;
      const { contentKeys, refusals } = contentKeysFrom(fields);
      if (contentKeys) {
        close(contentKeys);
        return;
      }
      refusalList.innerHTML = "";
      for (const refusal of refusals) {
        const item = document.createElement("li");
        item.textContent = refusal;
        refusalList.appendChild(item);
      }
    };
    const onCancel = () => close(null);
    playButton.addEventListener("click", onPlay);
    cancelButton.addEventListener("click", onCancel);
  });
}

// The preview shows what the build will do to the picture, so a file a clip
// takes as its picture carries the crop and that clip's timed text, and any
// other file plays plain.
async function previewSourcePicture(path, clipIndex = clipIndexShowing(path, null), { paused = false } = {}) {
  const { contentKeys, cancelled } = await contentKeysFor(path);
  if (cancelled) return;
  previewGeneration += 1;
  const generation = previewGeneration;
  const [numerator, denominator] = clipRate(activeTimeline().clips[clipIndex]);
  const loaded = previewFile(path, contentKeys, [], {
    paused,
    imageSequenceFps: { numerator, denominator },
  });
  forgetContentKeysIfRefused(path, loaded);
  previewedPackage = null;
  previewShowsJobPicture = clipIndex !== null;
  previewedClipIndex = clipIndex;
  setPreviewCrop(previewShowsJobPicture ? currentCrop() : null);
  if (!previewShowsJobPicture) return loaded;
  showPreviewTrack(clipSubtitlePath(clipIndex), "subtitle", loaded, generation);
  showPreviewTrack(document.getElementById("prop-ccap")?.value, "closed-caption", loaded, generation);
  // the load takes the container view's filters off
  if (containerViewToggle.checked && (await loaded) && generation === previewGeneration) refreshPicturePlacement();
  return loaded;
}

function clipSubtitlePath(clipIndex) {
  const subtitle = clipPreviewSubtitle(activeTimeline(), clipIndex);
  return subtitle === null ? null : assetPath(subtitle);
}

function clipRate(clip) {
  return (clip ? parseFrameRate(assetById(clip.picture).fps) : null) ?? activeTimeline().fps;
}

// a frame in another clip loads that clip's picture first
async function previewClipSourceAt(frame, { paused }) {
  const timeline = activeTimeline();
  const place = clipAtFrame(timeline, frame);
  if (!place) return false;
  const clip = timeline.clips[place.index];
  const path = assetPath(clip.picture);
  if (path !== previewShownPath && !(await previewSourcePicture(path, place.index, { paused }))) return false;
  previewedClipIndex = place.index;
  const [numerator, denominator] = clipRate(clip);
  await previewSeekOnceLoaded(((clip.inFrame + place.frameInClip) * denominator) / numerator);
  return true;
}

// the project's package plays the timeline's frames at the edit rate
function seekProjectPackage(frame) {
  return previewSeekOnceLoaded(frame / timelineEditRate());
}

// nothing happens while the preview plays neither a clip nor the project's package
setProjectTimelineSeeker((frame) => {
  if (previewedClipIndex !== null) loadKeepingTransport((options) => previewClipSourceAt(frame, options));
  else if (previewShowsProjectPackage()) seekProjectPackage(frame);
});

const TIMELINE_PLAYHEAD_POLL_MILLISECONDS = 250;

// a playhead before the clip's in point still sets the in point from the source frame under it
function previewTimelineFrame(positionSeconds) {
  if (previewedClipIndex !== null) {
    const timeline = activeTimeline();
    const [numerator, denominator] = clipRate(timeline.clips[previewedClipIndex]);
    const sourceFrame = Math.round((positionSeconds * numerator) / denominator);
    return timelineFrameAtSourceFrame(timeline, previewedClipIndex, sourceFrame);
  }
  if (previewShowsProjectPackage()) return Math.round(positionSeconds * timelineEditRate());
  return null;
}

async function followPreviewOnTimeline() {
  if (!isPreviewVisible() || (previewedClipIndex === null && !previewShowsProjectPackage())) return;
  // the player is not running
  const positionSeconds = await invoke("preview_get_position").catch(() => null);
  if (positionSeconds === null) return;
  const frame = previewTimelineFrame(positionSeconds);
  if (frame === null) return;
  setEditorPlayhead(frame);
  setProjectTimelinePlayhead(frame);
}

setInterval(followPreviewOnTimeline, TIMELINE_PLAYHEAD_POLL_MILLISECONDS);

// A built DCP carries the crop in its pictures already, and its timed text is
// read back out of the package rather than off the source files.
async function previewPackage(dirPath) {
  const { contentKeys, cancelled } = await contentKeysFor(dirPath);
  if (cancelled) return;
  previewGeneration += 1;
  const generation = previewGeneration;
  previewShowsJobPicture = false;
  previewedClipIndex = null;
  previewedPackage = dirPath;
  const loaded = previewDcp(dirPath, contentKeys);
  forgetContentKeysIfRefused(dirPath, loaded);
  setPreviewCrop(null);
  showPreviewTrack(dirPath, "subtitle", loaded, generation);
  showPreviewTrack(dirPath, "closed-caption", loaded, generation);
}

function currentCrop() {
  const crop = {};
  for (const side of CROP_SIDES) {
    crop[side] = parseInt(document.getElementById(`prop-crop-${side}`)?.value) || 0;
  }
  return CROP_SIDES.some(side => crop[side] > 0) ? crop : null;
}

function refreshPreviewCrop() {
  if (previewShowsJobPicture && isPreviewVisible()) setPreviewCrop(currentCrop());
}

for (const side of CROP_SIDES) {
  document.getElementById(`prop-crop-${side}`)?.addEventListener("input", refreshPreviewCrop);
}

async function showPreviewTrack(sourcePath, track, loaded, generation) {
  if (!sourcePath) return;
  let playable;
  try {
    const [numerator, denominator] = activeTimeline().fps;
    playable = await invoke("subtitle_file_for_preview", {
      sourcePath,
      track,
      frameRate: numerator / denominator,
    });
  } catch (e) {
    console.error(`[preview] ${track} not shown:`, e);
    setStatus(`Preview ${track}: ${e}`);
    return;
  }
  if (!(await loaded) || generation !== previewGeneration) return;
  if (track === "subtitle") setPreviewSubtitleFile(playable);
  else setPreviewCaptionFile(playable);
}

// === Post-build actions ===
function finishedOutputDir() {
  return document.getElementById("post-build-actions")?.dataset.output;
}

function recentTitleFor(packagePath) {
  const projectPath = projectPathBeside(packagePath);
  return getRecentProjects().find((r) => r.path === projectPath)?.title;
}

function showPostBuildActions(outputDir) {
  const row = document.getElementById("post-build-actions");
  if (!row) return;
  row.dataset.output = outputDir;
  row.hidden = false;
}

function hidePostBuildActions() {
  const row = document.getElementById("post-build-actions");
  if (row) row.hidden = true;
}

document.getElementById("post-build-play")?.addEventListener("click", () => {
  const output = finishedOutputDir();
  if (output) previewPackage(output);
});

document.getElementById("post-build-queue")?.addEventListener("click", () => {
  const output = finishedOutputDir();
  if (output) addToPlaylist(output, recentTitleFor(output));
});

document.getElementById("post-build-inspect")?.addEventListener("click", () => {
  const output = finishedOutputDir();
  if (!output) return;
  switchView("verify");
  document.getElementById("verify-path").textContent = output;
  setVerifyRunEnabled(true);
  runVerification();
});

document.getElementById("post-build-reveal")?.addEventListener("click", () => {
  const output = finishedOutputDir();
  if (output) revealItemInDir(output);
});

// === Verify ===
const NO_VERIFY_PACKAGE_TEXT = "No DCP selected";
const VERIFY_CANCELLED_TEXT = "Verification cancelled";
// a package chosen in the Verify view stays until another is chosen there
let verifyPackageChosen = false;
// the verify command running now, as { child }, or null
let runningVerification = null;

function setVerifyRunEnabled(hasPackage) {
  document.getElementById("verify-run").disabled = !hasPackage || runningVerification !== null;
}

function showVerifyPackage(dir) {
  const path = document.getElementById("verify-path");
  if (path.textContent === dir) return;
  path.textContent = dir;
  setVerifyRunEnabled(true);
  const resultsBox = document.getElementById("verify-results");
  resultsBox.textContent = "";
  resultsBox.classList.remove("visible");
  setVerifyReportSavable(false);
}

function showDefaultVerifyPackage() {
  if (verifyPackageChosen) return;
  const dir = verifyTarget({ previewedPackage, selectedPreview, openedPackage, outputPath: submittedPackage, packageBesideProject });
  showVerifyPackage(dir ?? NO_VERIFY_PACKAGE_TEXT);
  setVerifyRunEnabled(Boolean(dir));
}

document.getElementById("verify-browse")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (!dir) return;
  verifyPackageChosen = true;
  showVerifyPackage(dir);
});

function verifyPackageShown() {
  const dir = document.getElementById("verify-path").textContent;
  return Boolean(dir) && !dir.startsWith("No ");
}

function showVerifyRunning(running) {
  setVerifyRunEnabled(verifyPackageShown());
  document.getElementById("verify-cancel").hidden = !running;
  document.getElementById("verify-progress-section").hidden = !running;
  document.getElementById("verify-progress").removeAttribute("value");
  document.getElementById("verify-progress-text").textContent = "";
}

function showVerifyProgress(progress) {
  const { percent, text } = sidecarProgressDisplay(progress);
  document.getElementById("verify-progress").value = percent;
  document.getElementById("verify-progress-text").textContent = text;
}

function endVerification(text, status) {
  runningVerification = null;
  showVerifyRunning(false);
  document.getElementById("verify-results").textContent = text;
  setStatus(status);
}

async function runVerification() {
  if (!verifyPackageShown() || runningVerification) return;
  const dir = document.getElementById("verify-path").textContent;
  const run = { child: null };
  runningVerification = run;
  showVerifyRunning(true);

  const resultsBox = document.getElementById("verify-results");
  resultsBox.classList.add("visible");
  resultsBox.textContent = "Verifying...";
  setVerifyReportSavable(false);

  const args = ["verify", dir, "--strict", "--progress", ...(await verifyReportOutputArgs())];
  if (!document.getElementById("verify-mxf")?.checked) args.push("--no-picture-check");
  if (!document.getElementById("verify-hashes")?.checked) args.push("--no-hash-check");

  const cmd = Command.sidecar("dcpwizard", args);
  const stdout = [];
  const stderr = [];
  cmd.stdout.on("data", (line) => stdout.push(line));
  cmd.stderr.on("data", (line) => {
    const progress = parseSidecarProgress(line);
    if (!progress) stderr.push(line);
    else if (runningVerification === run) showVerifyProgress(progress);
  });
  cmd.on("error", (error) => stderr.push(`${error}\n`));
  cmd.on("close", ({ code }) => {
    // a cancelled run has already said so
    if (runningVerification !== run) return;
    if (code === 0) {
      endVerification("✓ DCP verification PASSED\n\n" + stdout.join(""), "Verification passed");
    } else {
      endVerification("✗ Verification failed\n\n" + stdout.join("") + stderr.join(""), "Verification failed");
    }
    setVerifyReportSavable(true);
  });
  try {
    run.child = await cmd.spawn();
  } catch (error) {
    endVerification(`✗ Verification failed\n\n${error}`, "Verification failed");
    return;
  }
  if (runningVerification !== run) await run.child.kill();
}

function cancelVerification() {
  const run = runningVerification;
  if (!run) return;
  endVerification(VERIFY_CANCELLED_TEXT, VERIFY_CANCELLED_TEXT);
  // a child still spawning is killed once spawn returns it
  run.child?.kill();
}

document.getElementById("verify-run")?.addEventListener("click", runVerification);
document.getElementById("verify-cancel")?.addEventListener("click", cancelVerification);
initVerifyReport({
  packageDirectory: () => document.getElementById("verify-path").textContent,
  setStatus,
});

// === Encryption & KDM ===
function fieldValue(id) {
  return document.getElementById(id)?.value || "";
}

function signerFields() {
  const prefs = getPrefs();
  return {
    signerCert: prefs.signingCert,
    signerKey: prefs.signingKey,
    signerIntermediate: prefs.signingIntermediate,
    signerRoot: prefs.signingRoot,
    offsetMinutes: -new Date().getTimezoneOffset(),
  };
}

function refreshSignerLine() {
  const line = document.getElementById("kdm-signer-line");
  if (line) line.textContent = describeSigner(getPrefs());
  checkKdmReady();
  checkRewrapReady();
}

function kdmFields() {
  const prefs = getPrefs();
  return {
    ...signerFields(),
    cplId: fieldValue("kdm-cpl-id").trim(),
    contentTitle: fieldValue("kdm-content-title").trim(),
    forThisMachine: document.getElementById("kdm-for-this-machine")?.checked || false,
    recipientCert: fieldValue("kdm-cert"),
    recipientFromSettings: prefs.recipientCert,
    keys: fieldValue("kdm-keys"),
    validFrom: fieldValue("kdm-from"),
    validTo: fieldValue("kdm-to"),
    formulation: fieldValue("kdm-formulation"),
    noForensicPicture: document.getElementById("kdm-no-forensic-picture")?.checked || false,
    audioMarking: fieldValue("kdm-audio-marking") || "on",
    audioMarkingChannel: fieldValue("kdm-audio-marking-channel"),
    output: fieldValue("kdm-output"),
  };
}

function rewrapFields() {
  return {
    ...signerFields(),
    dkdm: fieldValue("dkdm-file"),
    dkdmKey: fieldValue("dkdm-key"),
    recipientCert: fieldValue("dkdm-cert"),
    validFrom: fieldValue("dkdm-from"),
    validTo: fieldValue("dkdm-to"),
    formulation: fieldValue("dkdm-formulation"),
    noForensicPicture: document.getElementById("dkdm-no-forensic-picture")?.checked || false,
    audioMarking: fieldValue("dkdm-audio-marking") || "on",
    audioMarkingChannel: fieldValue("dkdm-audio-marking-channel"),
    output: fieldValue("dkdm-output"),
  };
}

function checkKdmReady() {
  const btn = document.getElementById("run-kdm");
  if (btn) btn.disabled = kdmRequest(kdmFields()).refusals.length > 0;
}

function checkRewrapReady() {
  const btn = document.getElementById("run-rewrap");
  if (btn) btn.disabled = rewrapRequest(rewrapFields()).refusals.length > 0;
}

function applyCplIdentity(identity) {
  document.getElementById("kdm-cpl-id").value = identity.id;
  document.getElementById("kdm-content-title").value = identity.title;
  checkKdmReady();
}

function showCplChoices(identities) {
  const field = document.getElementById("kdm-cpl-pick-field");
  const select = document.getElementById("kdm-cpl-pick");
  if (!field || !select) return;
  select.innerHTML = "";
  if (identities.length < 2) {
    field.hidden = true;
    return;
  }
  for (const identity of identities) {
    const option = document.createElement("option");
    option.value = identity.id;
    option.textContent = identity.title || identity.id;
    option.dataset.title = identity.title;
    select.appendChild(option);
  }
  field.hidden = false;
}

function useOwnKey(checkboxId, inputId, browseId, preference) {
  const checkbox = document.getElementById(checkboxId);
  const input = document.getElementById(inputId);
  const browse = document.getElementById(browseId);
  if (!checkbox || !input) return;
  const own = checkbox.checked;
  input.readOnly = true;
  if (browse) browse.disabled = own;
  if (own) input.value = preference || "";
}

document.getElementById("kdm-browse-dcp")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (!dir) return;
  document.getElementById("kdm-dcp").value = dir;
  try {
    const identities = await invoke("cpl_identities", { dcpDir: dir });
    showCplChoices(identities);
    applyCplIdentity(identities[0]);
  } catch (error) {
    showCplChoices([]);
    setStatus(`Could not read a composition from that package: ${error}`);
    checkKdmReady();
  }
});

document.getElementById("kdm-cpl-pick")?.addEventListener("change", (event) => {
  const option = event.target.selectedOptions[0];
  if (!option) return;
  applyCplIdentity({ id: option.value, title: option.dataset.title || "" });
});

document.getElementById("kdm-browse-cert")?.addEventListener("click", async () => {
  const file = await open({ directory: false });
  if (file) { document.getElementById("kdm-cert").value = file; checkKdmReady(); }
});
document.getElementById("kdm-browse-keys")?.addEventListener("click", async () => {
  const file = await open({ directory: false });
  if (file) { document.getElementById("kdm-keys").value = file; checkKdmReady(); }
});
document.getElementById("kdm-browse-output")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (!dir) return;
  const name = document.getElementById("kdm-for-this-machine")?.checked ? "dkdm.xml" : "kdm.xml";
  document.getElementById("kdm-output").value = `${dir}/${name}`;
  checkKdmReady();
});

for (const id of ["kdm-cpl-id", "kdm-content-title", "kdm-from", "kdm-to", "kdm-formulation", "kdm-audio-marking", "kdm-audio-marking-channel"]) {
  document.getElementById(id)?.addEventListener("input", checkKdmReady);
  document.getElementById(id)?.addEventListener("change", checkKdmReady);
}
document.getElementById("kdm-no-forensic-picture")?.addEventListener("change", checkKdmReady);
document.getElementById("kdm-for-this-machine")?.addEventListener("change", () => {
  useOwnKey("kdm-for-this-machine", "kdm-cert", "kdm-browse-cert", getPrefs().recipientCert);
  checkKdmReady();
});

document.getElementById("run-kdm")?.addEventListener("click", async () => {
  const request = kdmRequest(kdmFields());
  const resultsBox = document.getElementById("kdm-results");
  resultsBox.classList.add("visible");
  if (request.refusals.length) {
    resultsBox.textContent = request.refusals.join("\n");
    return;
  }
  resultsBox.textContent = "Making KDM…";
  const result = await Command.sidecar("dcpwizard", request.args).execute();
  resultsBox.textContent = result.code === 0
    ? "KDM written\n\n" + result.stdout
    : "Failed\n\n" + (result.stderr || result.stdout);
});

document.getElementById("dkdm-browse")?.addEventListener("click", async () => {
  const file = await open({ directory: false });
  if (file) { document.getElementById("dkdm-file").value = file; checkRewrapReady(); }
});
document.getElementById("dkdm-browse-key")?.addEventListener("click", async () => {
  const file = await open({ directory: false });
  if (file) { document.getElementById("dkdm-key").value = file; checkRewrapReady(); }
});
document.getElementById("dkdm-browse-cert")?.addEventListener("click", async () => {
  const file = await open({ directory: false });
  if (file) { document.getElementById("dkdm-cert").value = file; checkRewrapReady(); }
});
document.getElementById("dkdm-browse-output")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) { document.getElementById("dkdm-output").value = `${dir}/kdm.xml`; checkRewrapReady(); }
});
for (const id of ["dkdm-from", "dkdm-to", "dkdm-formulation", "dkdm-audio-marking", "dkdm-audio-marking-channel"]) {
  document.getElementById(id)?.addEventListener("input", checkRewrapReady);
  document.getElementById(id)?.addEventListener("change", checkRewrapReady);
}
document.getElementById("dkdm-no-forensic-picture")?.addEventListener("change", checkRewrapReady);

function markEmptyDateField(field) {
  field.classList.toggle("empty-date", field.value === "");
}
for (const field of document.querySelectorAll('input[type="datetime-local"]')) {
  markEmptyDateField(field);
  field.addEventListener("input", () => markEmptyDateField(field));
  field.addEventListener("change", () => markEmptyDateField(field));
}
document.getElementById("dkdm-use-own-key")?.addEventListener("change", () => {
  useOwnKey("dkdm-use-own-key", "dkdm-key", "dkdm-browse-key", getPrefs().recipientKey);
  checkRewrapReady();
});

document.getElementById("run-rewrap")?.addEventListener("click", async () => {
  const request = rewrapRequest(rewrapFields());
  const resultsBox = document.getElementById("rewrap-results");
  resultsBox.classList.add("visible");
  if (request.refusals.length) {
    resultsBox.textContent = request.refusals.join("\n");
    return;
  }
  resultsBox.textContent = "Making KDM…";
  const result = await Command.sidecar("dcpwizard", request.args).execute();
  resultsBox.textContent = result.code === 0
    ? "KDM written\n\n" + result.stdout
    : "Failed\n\n" + (result.stderr || result.stdout);
});

// === Version File (Supplemental DCP) ===
let vfNextId = 1;
const vfReplacements = [{ id: vfNextId++, reel: 1, picture: "", sound: "" }];

function renderVfReplacements() {
  const list = document.getElementById("vf-repl-list");
  if (!list) return;
  list.innerHTML = vfReplacements.map(r => `
    <div class="field-row vf-repl-row" data-id="${r.id}">
      <div class="prop-field vf-reel-field">
        <label>Reel</label>
        <input type="number" class="vf-reel-num" min="1" value="${r.reel}">
      </div>
      <div class="prop-field">
        <label>Picture (optional)</label>
        <div class="input-with-btn">
          <input type="text" class="vf-picture" value="${r.picture}" placeholder="J2K dir or .mxf…" readonly>
          <button class="btn-sm vf-browse-picture" type="button">…</button>
          <button class="btn-sm vf-browse-picture-mxf" type="button">MXF…</button>
        </div>
      </div>
      <div class="prop-field">
        <label>Sound (optional)</label>
        <div class="input-with-btn">
          <input type="text" class="vf-sound" value="${r.sound}" placeholder="WAV or .mxf…" readonly>
          <button class="btn-sm vf-browse-sound" type="button">…</button>
        </div>
      </div>
      <button class="btn-sm vf-remove" type="button" title="Remove reel" ${vfReplacements.length <= 1 ? "disabled" : ""}>✕</button>
    </div>
  `).join("");
  checkVfReady();
}

function checkVfReady() {
  const btn = document.getElementById("vf-create");
  if (!btn) return;
  const ok = document.getElementById("vf-ov")?.value &&
    document.getElementById("vf-output")?.value &&
    vfReplacements.some(r => r.picture || r.sound);
  btn.disabled = !ok;
}

document.getElementById("vf-browse-ov")?.addEventListener("click", async () => {
  const d = await open({ directory: true });
  if (d) { document.getElementById("vf-ov").value = d; checkVfReady(); }
});
document.getElementById("vf-browse-output")?.addEventListener("click", async () => {
  const d = await open({ directory: true });
  if (d) { document.getElementById("vf-output").value = d; checkVfReady(); }
});
document.getElementById("vf-title")?.addEventListener("input", checkVfReady);

document.getElementById("vf-add-repl")?.addEventListener("click", () => {
  const maxReel = vfReplacements.reduce((m, r) => Math.max(m, parseInt(r.reel) || 0), 0);
  vfReplacements.push({ id: vfNextId++, reel: maxReel + 1, picture: "", sound: "" });
  renderVfReplacements();
});

// Per-row picker / remove via delegation (rows are re-rendered).
document.getElementById("vf-repl-list")?.addEventListener("click", async (e) => {
  const row = e.target.closest(".vf-repl-row");
  if (!row) return;
  const rec = vfReplacements.find(r => r.id === parseInt(row.dataset.id));
  if (!rec) return;
  if (e.target.classList.contains("vf-browse-picture")) {
    const d = await open({ directory: true });
    if (d) { rec.picture = d; renderVfReplacements(); }
  } else if (e.target.classList.contains("vf-browse-picture-mxf")) {
    const f = await open({ directory: false, filters: [{ name: "MXF", extensions: ["mxf"] }] });
    if (f) { rec.picture = f; renderVfReplacements(); }
  } else if (e.target.classList.contains("vf-browse-sound")) {
    const f = await open({ directory: false, filters: [{ name: "Audio/MXF", extensions: ["wav", "mxf"] }, { name: "All", extensions: ["*"] }] });
    if (f) { rec.sound = f; renderVfReplacements(); }
  } else if (e.target.classList.contains("vf-remove")) {
    if (vfReplacements.length <= 1) return;
    vfReplacements.splice(vfReplacements.findIndex(r => r.id === rec.id), 1);
    renderVfReplacements();
  }
});
// Reel number edits shouldn't re-render (would drop focus).
document.getElementById("vf-repl-list")?.addEventListener("input", (e) => {
  if (!e.target.classList.contains("vf-reel-num")) return;
  const row = e.target.closest(".vf-repl-row");
  const rec = vfReplacements.find(r => r.id === parseInt(row.dataset.id));
  if (rec) rec.reel = e.target.value;
});

document.getElementById("vf-create")?.addEventListener("click", async () => {
  const ov = document.getElementById("vf-ov")?.value;
  const output = document.getElementById("vf-output")?.value;
  const title = document.getElementById("vf-title")?.value?.trim();
  if (!ov || !output) { tauriMessage("Select the OV and output directories"); return; }

  const replacements = vfReplacements
    .map(r => ({ reel_number: parseInt(r.reel) || 0, picture: r.picture || null, sound: r.sound || null }))
    .filter(r => r.picture || r.sound);
  if (replacements.length === 0) { tauriMessage("Add at least one reel with a picture or sound"); return; }

  const box = document.getElementById("vf-results");
  box.classList.add("visible");
  box.textContent = "Creating Version File DCP…";
  setStatus("Creating Version File…");
  try {
    const packageDir = await invoke("create_vf", { ovDir: ov, outputDir: output, title: title || null, replacements });
    box.textContent = `✓ Created Version File DCP at ${packageDir}`;
    setStatus("Version File created");
  } catch (e) {
    box.textContent = "✗ " + e;
    setStatus("Version File failed: " + e);
  }
});

renderVfReplacements();

// === Rebuild DCP ===
const REBUILD_RUNNING_TEXT = "Rebuilding\u2026";
const REBUILT_PREFIX = "Rebuilt into ";
const rebuildRatings = [];
let rebuildSourceReadable = false;

function rebuildFields() {
  return {
    source: document.getElementById("rebuild-source").value,
    outputParent: document.getElementById("rebuild-output").value,
    title: document.getElementById("rebuild-title").value,
    container: document.getElementById("rebuild-container").value,
    containerDims: document.getElementById("rebuild-container-dims").value,
    bitRate: document.getElementById("rebuild-bit-rate").value,
  };
}

function checkRebuildReady() {
  document.getElementById("rebuild-start").disabled = !rebuildReady(rebuildFields(), rebuildSourceReadable);
}

const renderRebuildRatings = wireRatingRows({
  listId: "rebuild-rating-list",
  addButtonId: "rebuild-add-rating",
  rows: rebuildRatings,
  onChange: () => {},
});

function showRebuildResult(text, packagePath) {
  const box = document.getElementById("rebuild-results");
  const reveal = document.getElementById("rebuild-reveal");
  box.classList.add("visible");
  document.getElementById("rebuild-result-text").textContent = text;
  reveal.hidden = !packagePath;
  reveal.dataset.path = packagePath || "";
}

function setRebuildRunning(running) {
  document.getElementById("rebuild-start").disabled = running;
  document.getElementById("rebuild-cancel").hidden = !running;
}

async function inspectRebuildSource(source) {
  const summary = document.getElementById("rebuild-source-summary");
  summary.classList.add("visible");
  rebuildSourceReadable = false;
  try {
    const read = await invoke("rebuild_inspect", { dcpDir: source });
    summary.textContent = sourceSummary(read);
    document.getElementById("rebuild-title").value = read.title;
    rebuildRatings.splice(0, rebuildRatings.length, ...ratingRowsFrom(read.ratings));
    rebuildSourceReadable = true;
  } catch (error) {
    summary.textContent = String(error);
    rebuildRatings.splice(0, rebuildRatings.length);
  }
  renderRebuildRatings();
  checkRebuildReady();
}

document.getElementById("rebuild-browse-source").addEventListener("click", async () => {
  const directory = await open({ directory: true });
  if (!directory) return;
  document.getElementById("rebuild-source").value = directory;
  await inspectRebuildSource(directory);
});
document.getElementById("rebuild-browse-output").addEventListener("click", async () => {
  const directory = await open({ directory: true });
  if (!directory) return;
  document.getElementById("rebuild-output").value = directory;
  checkRebuildReady();
});
document.getElementById("rebuild-title").addEventListener("input", checkRebuildReady);
document.getElementById("rebuild-container").addEventListener("change", (event) => {
  document.getElementById("rebuild-container-dims-field").hidden = event.target.value !== CUSTOM_CONTAINER;
});

listen("rebuild-progress", (event) => {
  document.getElementById("rebuild-progress").value = event.payload.percent;
  document.getElementById("rebuild-progress-text").textContent = rebuildProgressText(event.payload);
});

document.getElementById("rebuild-start").addEventListener("click", async () => {
  const { request, refusals } = rebuildRequestFrom(rebuildFields(), rebuildJoinedItems, rebuildRatings);
  if (refusals) {
    showRebuildResult(refusals.join("\n"));
    return;
  }
  setRebuildRunning(true);
  document.getElementById("rebuild-progress").value = 0;
  document.getElementById("rebuild-progress-text").textContent = "";
  showRebuildResult(REBUILD_RUNNING_TEXT);
  try {
    const packagePath = await invoke("rebuild_dcp", { request });
    showRebuildResult(`${REBUILT_PREFIX}${packagePath}`, packagePath);
  } catch (error) {
    showRebuildResult(String(error));
  } finally {
    setRebuildRunning(false);
    checkRebuildReady();
  }
});

document.getElementById("rebuild-cancel").addEventListener("click", () => invoke("rebuild_cancel"));

document.getElementById("rebuild-reveal").addEventListener("click", (event) => {
  revealItemInDir(event.target.dataset.path);
});

// === Export DCP ===
const EXPORT_FIELD_IDS = {
  input: "export-input",
  output: "export-output",
  format: "export-format",
  masterColourspace: "export-colourspace",
  crf: "export-crf",
  audio: "export-audio",
  kdm: "export-kdm",
  recipientKey: "export-recipient-key",
  keys: "export-keys",
};

function exportFields() {
  return Object.fromEntries(
    Object.entries(EXPORT_FIELD_IDS).map(([field, id]) => [field, document.getElementById(id).value]),
  );
}

async function browseExportFile(fieldId, filters) {
  const path = await open({ directory: false, multiple: false, filters });
  if (path) document.getElementById(fieldId).value = path;
}

function showExportResult(text, revealedPath) {
  const box = document.getElementById("export-results");
  const reveal = document.getElementById("export-reveal");
  box.classList.add("visible");
  document.getElementById("export-result-text").textContent = text;
  reveal.hidden = !revealedPath;
  reveal.dataset.path = revealedPath || "";
}

function setExportRunning(running) {
  document.getElementById("export-start").disabled = running;
  document.getElementById("export-cancel").disabled = !running;
}

document.getElementById("export-browse-folder")?.addEventListener("click", async () => {
  const directory = await open({ directory: true });
  if (directory) document.getElementById("export-input").value = directory;
});
document.getElementById("export-browse-file")?.addEventListener("click", () =>
  browseExportFile("export-input", [{ name: "CPL or MXF", extensions: ["xml", "mxf"] }]));
document.getElementById("export-browse-audio")?.addEventListener("click", () =>
  browseExportFile("export-audio", [{ name: "Sound", extensions: ["mxf", "wav"] }]));
document.getElementById("export-browse-kdm")?.addEventListener("click", async () => {
  await browseExportFile("export-kdm", [{ name: "KDM", extensions: ["xml"] }, { name: "All", extensions: ["*"] }]);
  if (document.getElementById(EXPORT_FIELD_IDS.kdm).value) prefillRecipientKeyBesideKdm(EXPORT_FIELD_IDS.recipientKey);
});
document.getElementById("export-browse-recipient-key")?.addEventListener("click", () =>
  browseExportFile("export-recipient-key", [{ name: "Private key", extensions: ["pem", "key"] }, { name: "All", extensions: ["*"] }]));
document.getElementById("export-browse-keys")?.addEventListener("click", () =>
  browseExportFile("export-keys", [{ name: "KEYS.json", extensions: ["json"] }]));

document.getElementById("export-format")?.addEventListener("change", (event) => {
  document.getElementById("export-crf-field").hidden = !takesCrf(event.target.value);
});

document.getElementById("export-browse-output")?.addEventListener("click", async () => {
  const format = document.getElementById("export-format").value;
  if (!isMovieFormat(format)) {
    const directory = await open({ directory: true });
    if (directory) document.getElementById("export-output").value = directory;
    return;
  }
  const extensions = movieExtensions(format);
  const file = await save({
    defaultPath: `export.${extensions[0]}`,
    filters: [{ name: "Export", extensions }],
  });
  if (file) document.getElementById("export-output").value = withMovieExtension(file, format);
});

listen("export-progress", (event) => {
  document.getElementById("export-progress").value = exportProgressPercent(event.payload);
  document.getElementById("export-progress-text").textContent = exportProgressText(event.payload);
});

document.getElementById("export-start")?.addEventListener("click", async () => {
  const { request, refusals } = exportRequestFrom(exportFields());
  if (refusals) {
    showExportResult(refusals.join("\n"));
    return;
  }
  setExportRunning(true);
  document.getElementById("export-progress").value = 0;
  document.getElementById("export-progress-text").textContent = "";
  showExportResult("Exporting…");
  try {
    await invoke("export_dcp", { request });
    showExportResult(`Exported to ${request.output}`, request.output);
  } catch (error) {
    showExportResult(String(error));
  } finally {
    setExportRunning(false);
  }
});

document.getElementById("export-cancel")?.addEventListener("click", () => invoke("export_cancel"));

document.getElementById("export-reveal")?.addEventListener("click", (event) => {
  revealItemInDir(event.target.dataset.path);
});

// === Jobs ===
const DAEMON_JOB_SOURCE = "daemon";
const DAEMON_ONLINE_STATUS = "Online";
const DAEMON_OFFLINE_STATUS = "Offline";
const DAEMON_ERROR_STATUS = "Error";
// `batch list` prints one header line before its jobs.
const DAEMON_JOB_LIST_HEADER_LINES = 1;

function daemonJobRows(stdout) {
  const lines = stdout.trim().split("\n");
  if (lines.length <= 1 || lines[0].startsWith("No jobs")) return [];
  return lines.slice(DAEMON_JOB_LIST_HEADER_LINES).filter(line => line.trim()).map(line => {
    const [id, state, progress, type] = line.trim().split(/\s+/);
    return {
      id,
      label: type,
      state,
      progress,
      message: "",
      cancel: () => Command.sidecar("dcpwizard", ["batch", "cancel", id]).execute(),
      move: (beforeId) => Command.sidecar("dcpwizard", ["batch", "move", id, ...(beforeId === null ? [] : ["--before", beforeId])]).execute(),
    };
  });
}

async function batchDaemonJobs() {
  try {
    const result = await Command.sidecar("dcpwizard", ["batch", "list"]).execute();
    if (result.code !== 0) {
      return { source: DAEMON_JOB_SOURCE, status: DAEMON_OFFLINE_STATUS, rows: [] };
    }
    return {
      source: DAEMON_JOB_SOURCE,
      status: DAEMON_ONLINE_STATUS,
      rows: daemonJobRows(result.stdout),
    };
  } catch {
    return { source: DAEMON_JOB_SOURCE, status: DAEMON_ERROR_STATUS, rows: [] };
  }
}

initJobsPanel({
  tableBody: document.getElementById("jobs-tbody"),
  statusBadge: document.getElementById("jobs-status"),
  refreshButton: document.getElementById("jobs-refresh"),
  extraRows: batchDaemonJobs,
});

// === Status bar ===
function setStatus(text) {
  const el = document.getElementById("status-text");
  if (el) {
    el.textContent = text;
    el.title = text;
  }
}

let lastValidation = null;

function resetStatusBar() {
  setStatus("");
  lastValidation = null;
  const validEl = document.getElementById("status-validation");
  if (validEl) {
    validEl.textContent = "";
    validEl.title = "";
  }
}

document.getElementById("status-validation")?.addEventListener("click", () => {
  if (!lastValidation) return;
  const errors = lastValidation.errors || [];
  const warnings = lastValidation.warnings || [];
  const text = [
    ...errors.map((e) => `ERROR: ${e}`),
    ...warnings.map((w) => `WARNING: ${w}`),
  ].join("\n\n");
  if (!text) return;
  tauriMessage(text, {
    title: "Validation",
    kind: errors.length ? "error" : "warning",
  });
});

// === Free disk ===
const DISK_REFRESH_MS = 30000;
const DISK_LOW_PERCENT = 10;

function formatBytes(bytes) {
  const units = ["B", "KB", "MB", "GB", "TB", "PB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) { value /= 1000; unit++; }
  return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`;
}

async function refreshDiskSpace() {
  const el = document.getElementById("status-disk");
  if (!el) return;
  const path = document.getElementById("prop-output")?.value || await defaultOutputFolder();
  let space;
  try {
    space = await invoke("disk_space", { path });
  } catch {
    el.textContent = "";
    el.title = "";
    return;
  }
  const percent = Math.round(space.percent_free);
  el.textContent = `💾 ${percent}%`;
  el.title = `Free disk space on the drive of the output folder ${path}: ${formatBytes(space.free_bytes)} free of ${formatBytes(space.total_bytes)}`;
  el.style.color = percent <= DISK_LOW_PERCENT ? "#ff6b6b" : "";
}

refreshDiskSpace();
setInterval(refreshDiskSpace, DISK_REFRESH_MS);

// === Title sync ===
function setProjectTitle(title) {
  const titleElement = document.getElementById("prop-title");
  titleElement.value = title;
  titleElement.dispatchEvent(new Event("input"));
}

document.getElementById("prop-title")?.addEventListener("input", (e) => {
  const title = e.target.value.trim();
  project.title = title;
});

// === Tools: Encode J2K ===
document.getElementById("enc-browse-input")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) { document.getElementById("enc-input").value = dir; checkEncodeReady(); }
});
document.getElementById("enc-browse-output")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) { document.getElementById("enc-output").value = dir; checkEncodeReady(); }
});

function checkEncodeReady() {
  const btn = document.getElementById("run-encode");
  if (btn) btn.disabled = !(document.getElementById("enc-input")?.value && document.getElementById("enc-output")?.value);
}

document.getElementById("run-encode")?.addEventListener("click", async () => {
  const input = document.getElementById("enc-input").value;
  const output = document.getElementById("enc-output").value;
  const container = document.getElementById("enc-resolution").value;
  const bandwidth = document.getElementById("enc-bandwidth").value;
  const framerate = document.getElementById("enc-framerate").value;
  const resultsBox = document.getElementById("encode-results");
  resultsBox.classList.add("visible");
  resultsBox.textContent = "Encoding...";
  const args = ["encode", "-i", input, "-o", output, "--bandwidth", bandwidth, "--fps", framerate, "--container", container, "--progress"];
  const result = await runWithProgress(Command.sidecar("dcpwizard", args), ({ text }) => { resultsBox.textContent = text; });
  resultsBox.textContent = result.code === 0
    ? "✓ Encode complete\n\n" + result.stdout
    : "✗ Failed\n\n" + (result.stderr || result.stdout);
});

// === Tools: Transcode ===
document.getElementById("tc-browse-input")?.addEventListener("click", async () => {
  const file = await open({ directory: false, filters: [{ name: 'Video', extensions: ['mp4','mkv','mov','avi','mxf','webm'] }, { name: 'All', extensions: ['*'] }] });
  if (file) { document.getElementById("tc-input").value = file; checkTranscodeReady(); }
});
document.getElementById("tc-browse-output")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) { document.getElementById("tc-output").value = dir; checkTranscodeReady(); }
});

function checkTranscodeReady() {
  const btn = document.getElementById("tc-start");
  if (btn) btn.disabled = !(document.getElementById("tc-input")?.value && document.getElementById("tc-output")?.value);
}

document.getElementById("tc-start")?.addEventListener("click", async () => {
  const input = document.getElementById("tc-input").value;
  const output = document.getElementById("tc-output").value;
  const format = document.getElementById("tc-format").value;
  const bitdepth = document.getElementById("tc-bitdepth").value;
  const resultsBox = document.getElementById("tc-results");
  resultsBox.classList.add("visible");
  resultsBox.textContent = "Transcoding...";
  const args = ["transcode", "-i", input, "-o", output, "--format", format, "--bit-depth", bitdepth, "--progress"];
  const result = await runWithProgress(Command.sidecar("dcpwizard", args), ({ text }) => { resultsBox.textContent = text; });
  resultsBox.textContent = result.code === 0
    ? "✓ Transcode complete\n\n" + result.stdout
    : "✗ Failed\n\n" + (result.stderr || result.stdout);
});

// === Tools: Loudness ===
document.getElementById("loud-browse")?.addEventListener("click", async () => {
  const file = await open({ directory: false, filters: [{ name: 'Audio', extensions: ['wav','mxf'] }, { name: 'All', extensions: ['*'] }] });
  if (file) { document.getElementById("loud-input").value = file; document.getElementById("loud-measure").disabled = false; }
});

initLoudnessToolPanel({
  measureSoundFile: (sound, onPercent) => invoke("measure_sound_file", { sound, progress: new Channel(onPercent) }),
});

// === Tools: Copy DCP ===
document.getElementById("copy-browse-source")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) { document.getElementById("copy-source").value = dir; checkCopyReady(); }
});
document.getElementById("copy-browse-dest")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) { document.getElementById("copy-dest").value = dir; checkCopyReady(); }
});

const COPY_CANCELLED_TEXT = "Copy cancelled. The partial copy is still on the destination.";
let runningCopy = null;

function checkCopyReady() {
  const btn = document.getElementById("copy-start");
  const chosen = document.getElementById("copy-source")?.value && document.getElementById("copy-dest")?.value;
  if (btn) btn.disabled = Boolean(runningCopy) || !chosen;
}

function showCopyRunning(running) {
  checkCopyReady();
  document.getElementById("copy-cancel").hidden = !running;
  document.getElementById("copy-progress-section").hidden = !running;
  document.getElementById("copy-progress").removeAttribute("value");
  document.getElementById("copy-progress-text").textContent = "";
}

function endCopy(text) {
  runningCopy = null;
  showCopyRunning(false);
  document.getElementById("copy-results").textContent = text;
}

document.getElementById("copy-start")?.addEventListener("click", async () => {
  if (runningCopy) return;
  const source = document.getElementById("copy-source").value;
  const dest = document.getElementById("copy-dest").value;
  const run = { child: null };
  runningCopy = run;
  showCopyRunning(true);
  const resultsBox = document.getElementById("copy-results");
  resultsBox.classList.add("visible");
  resultsBox.textContent = "Copying...";

  const cmd = Command.sidecar("dcpwizard", ["copy", "--src", source, "--dst", dest, "--progress"]);
  const stdout = [];
  const stderr = [];
  cmd.stdout.on("data", (line) => stdout.push(line));
  cmd.stderr.on("data", (line) => {
    const progress = parseSidecarProgress(line);
    if (!progress) {
      stderr.push(line);
      return;
    }
    if (runningCopy !== run) return;
    const { percent, text } = sidecarProgressDisplay(progress);
    document.getElementById("copy-progress").value = percent;
    document.getElementById("copy-progress-text").textContent = text;
  });
  cmd.on("error", (error) => stderr.push(`${error}\n`));
  cmd.on("close", ({ code }) => {
    if (runningCopy !== run) return;
    endCopy(code === 0
      ? "✓ Copy complete\n\n" + stdout.join("")
      : "✗ Failed\n\n" + (stderr.join("") || stdout.join("")));
  });
  try {
    run.child = await cmd.spawn();
  } catch (error) {
    endCopy(`✗ Failed\n\n${error}`);
    return;
  }
  if (runningCopy !== run) await run.child.kill();
});

document.getElementById("copy-cancel")?.addEventListener("click", () => {
  const run = runningCopy;
  if (!run) return;
  endCopy(COPY_CANCELLED_TEXT);
  run.child?.kill();
});

// === Tools: QC Report ===
document.getElementById("report-browse")?.addEventListener("click", async () => {
  const dir = await open({ directory: true });
  if (dir) { document.getElementById("report-dcp").value = dir; document.getElementById("report-start").disabled = false; }
});

document.getElementById("report-start")?.addEventListener("click", async () => {
  const dcp = document.getElementById("report-dcp").value;
  const reportPath = qcReportPathBeside(dcp);
  const resultsBox = document.getElementById("report-results");
  resultsBox.classList.add("visible");
  resultsBox.textContent = "Generating report...";
  const args = ["report", "--dcp", dcp, "-o", reportPath];
  const cmd = Command.sidecar("dcpwizard", args);
  const result = await cmd.execute();
  resultsBox.textContent = result.code === 0
    ? `✓ Report written to ${reportPath}\n\n${result.stdout}`
    : "✗ Failed\n\n" + (result.stderr || result.stdout);
});

// === Projects ===
function buildPanel() {
  return { elementById: (id) => document.getElementById(id), project, markerRows, ratings, joinedItems };
}

function serializeBuildPanel() {
  return serializeForm({ ...buildPanel(), audioMap: audioMapSpec() });
}

async function restoreBuildPanel(saved, projectPath) {
  const { form, notRestored } = restoreFormState(saved, buildPanelDefaults, buildPanel());
  nextAssetId = Math.max(0, ...project.assets.map((asset) => asset.id)) + 1;
  nextCplId = Math.max(0, ...project.compositions.map((composition) => composition.id)) + 1;
  markerNextId = markerRows.length + 1;
  const profileSelect = document.getElementById("prop-profile");
  profileSelect.value = "";
  profileSelect.dispatchEvent(new Event("change"));
  clearDetectedValues();

  const labels = await markerLabelsRequest;
  document.getElementById("prop-markers").replaceChildren(...markerRows.map((row) => markerRowElement(row, labels)));
  renderRatings();
  renderCplTabs();
  // undefined matches no sound path, not even none, so the matrix is drawn again
  audioMapSource = undefined;
  previewedClipIndex = null;
  takeTrimFields();
  storeActiveTimeline(withSplitAtReelStarts(activeTimeline()));
  showActiveTimeline();
  probeUnprobedClips();
  renderAssets();
  submittedPackage = null;
  openedPackage = null;
  previewedPackage = null;
  const packagePath = projectPath ? packagePathBeside(projectPath) : null;
  packageBesideProject = packagePath && (await existsInScope(packagePath)) ? packagePath : null;
  const builtRequestText = packageBesideProject && finishedBuildRequest(FINISHED_BUILDS_KEY, packageBesideProject);
  finishedBuild = builtRequestText ? { requestText: builtRequestText, packagePath: packageBesideProject } : null;
  clearPreviewSelection();
  stopPreview();
  if (isPreviewVisible()) previewCurrentTarget();
  refreshPreviewCrop();
  refreshDiskSpace();

  const unroutedCells = await fillAudioMap(form.audioMap);
  if (unroutedCells) notRestored.push(`${unroutedCells} audio map routes`);

  const joined = [...joinedItems.head, ...joinedItems.tail];
  await refreshLibrary();
  const inLibrary = new Set(libraryItems.map((item) => item.name));
  notRestored.push(...joined.filter((name) => !inLibrary.has(name)).map((name) => `library item ${name}`));
  if (document.getElementById("view-verify").classList.contains("active")) showDefaultVerifyPackage();
  updateBuildButton();
  return notRestored;
}

async function retitleRecentPackage(packagePath, projectPath) {
  const { form } = readProjectFile(await readTextFile(projectPath), "dcpwizard", PROJECT_FILE_VERSION, PROJECT_FILE_MIGRATIONS);
  const { isdcfNaming } = { ...buildPanelDefaults, ...form };
  const folderName = packagePath.split(/[/\\]/).pop();
  // retitle_dcp rebuilds the ISDCF name around a new title part
  const title = await askForText({
    title: "Retitle DCP",
    label: "New content title",
    value: isdcfNaming ? folderName.split("_")[0] : folderName,
  });
  if (!title?.trim()) return;
  const ok = await tauriConfirm(
    `Retitle to ${title}? The CPL gets a new composition id, so any KDM or delivery made from the old one no longer matches. A signed package loses its signature.`,
    { title: "Retitle DCP", kind: "warning" },
  );
  if (!ok) return;
  let newPath;
  try {
    newPath = await invoke("retitle_dcp", { path: packagePath, title, isdcfNaming });
  } catch (e) {
    tauriMessage(String(e), { title: "Retitle failed", kind: "error" });
    return;
  }
  setStatus(`Retitled to ${title.trim()}`);
  // keeps the project file beside a renamed package folder
  if (newPath === packagePath) addRecentProject(projectPath, title.trim());
  else await moveProjectFile(projectPath, projectPathBeside(newPath), title.trim());
}

async function deleteRecentPackage(packagePath) {
  const ok = await tauriConfirm(`Delete ${packagePath} and everything in it?`, {
    title: "Delete DCP",
    kind: "warning",
  });
  if (!ok) return;
  try {
    await invoke("delete_dcp", { path: packagePath });
  } catch (e) {
    tauriMessage(String(e), { title: "Delete failed", kind: "error" });
    renderRecentProjects();
    return;
  }
  setStatus(`Deleted ${packagePath}`);
  renderRecentProjects();
  refreshDiskSpace();
}

// === Desktop Notifications ===
function notifyBuildComplete(success, title) {
  if (Notification.permission === "granted") {
    new Notification(success ? "Build Complete" : "Build Failed", {
      body: success ? `"${title}" built successfully` : `"${title}" build failed`,
      icon: success ? undefined : undefined,
    });
  } else if (Notification.permission !== "denied") {
    Notification.requestPermission();
  }
}

// Request notification permission early
if ("Notification" in window && Notification.permission === "default") {
  Notification.requestPermission();
}

// === Status Bar Stats ===
function updateStatusStats() {
  const el = document.getElementById("status-stats");
  if (!el) return;
  const n = project.assets.length;
  const v = project.assets.filter(a => a.type === 'video').length;
  const a = project.assets.filter(a => a.type === 'audio').length;
  if (n === 0) { el.textContent = ""; } else {
    const parts = [];
    if (v) parts.push(`${v} video`);
    if (a) parts.push(`${a} audio`);
    const s = project.assets.filter(a => a.type === 'subtitle').length;
    if (s) parts.push(`${s} sub`);
    el.textContent = `${n} assets (${parts.join(', ')})`;
  }
  updateToolbarState();
}

// === Toolbar Button State ===
function beginBuild(title) {
  buildsInFlight.beginBuild(title);
  hidePostBuildActions();
  updateToolbarState();
}

function endBuild(title) {
  buildsInFlight.endBuild(title);
  updateToolbarState();
  refreshDiskSpace();
}

const BUILD_BUTTON_TEXT = "Build DCP";
const BUILT_BUTTON_TEXT = "DCP Built";
const FINISHED_BUILD_CHECK_MILLISECONDS = 1000;
const FINISHED_BUILDS_KEY = "dcpwizard-finished-builds";
let finishedBuild = null;

function updateBuildButton() {
  const buildBtn = document.getElementById("btn-build");
  if (!buildBtn) return;
  const hasVideo = activeTimeline().clips.length > 0;
  const title = document.getElementById("prop-title")?.value?.trim();
  const alreadyBuilt = finishedBuild !== null && JSON.stringify(currentJobRequest()) === finishedBuild.requestText;
  buildBtn.disabled = !(hasVideo && title) || buildsInFlight.buildInFlight(title) || alreadyBuilt;
  buildBtn.textContent = alreadyBuilt ? BUILT_BUTTON_TEXT : BUILD_BUTTON_TEXT;
}

// polled, since the form changes through many paths
async function refreshFinishedBuild() {
  if (finishedBuild && !(await existsInScope(finishedBuild.packagePath))) {
    forgetFinishedBuild(FINISHED_BUILDS_KEY, finishedBuild.packagePath);
    finishedBuild = null;
  }
  if (packageBesideProject && !(await existsInScope(packageBesideProject))) packageBesideProject = null;
  updateToolbarState();
}

setInterval(refreshFinishedBuild, FINISHED_BUILD_CHECK_MILLISECONDS);

function updateToolbarState() {
  updateBuildButton();
  const previewBtn = document.getElementById("btn-preview");
  const target = previewTarget(previewTargetInput());
  if (previewBtn) previewBtn.disabled = !previewButtonEnabled(target, previewShownPath, previewPlaybackEnded);
  setActionButtonTooltip("preview", previewButtonTitle(target, "DCP"));
  refreshMarkerFromPlayerButtons();
}

// Keep title in sync and update toolbar state
const _origTitleHandler = document.getElementById("prop-title");
_origTitleHandler?.addEventListener("input", () => { updateToolbarState(); });

// === Context Menu ===
const ctxMenu = document.getElementById("context-menu");
let ctxAssetId = null;

function showContextMenu(e, assetId) {
  e.preventDefault();
  ctxAssetId = assetId;
  ctxMenu.style.left = e.clientX + "px";
  ctxMenu.style.top = e.clientY + "px";
  ctxMenu.hidden = false;
}

document.addEventListener("click", () => { if (ctxMenu) ctxMenu.hidden = true; });

function takeAssetOut(asset) {
  project.assets = project.assets.filter(a => a !== asset);
  for (const composition of project.compositions) composition.timeline = withoutAsset(composition.timeline, asset.id);
  if (asset.path && previewShownPath === asset.path) stopPreview();
  if (selectedPreview?.kind === "source" && selectedPreview.path === asset.path) clearPreviewSelection();
  renderAssets();
  showActiveTimeline();
}

async function removeAsset(assetId) {
  const asset = project.assets.find(a => a.id === assetId);
  if (!asset) return;
  if (!(await tauriConfirm(`Remove "${asset.name}" from Assets and every composition that uses it? The source files will stay on disk.`))) return;
  if (!project.assets.includes(asset)) return;
  takeAssetOut(asset);
  setStatus(`Removed "${asset.name}" from the project`);
}

ctxMenu?.querySelectorAll("button").forEach(btn => {
  btn.addEventListener("click", () => {
    const action = btn.dataset.action;
    const asset = project.assets.find(a => a.id === ctxAssetId);
    if (!asset) return;
    if (action === "preview") {
      previewAsset(ctxAssetId);
    } else if (action === "remove") {
      removeAsset(ctxAssetId);
    } else if (action === "reveal") {
      // reveals the file in the OS file manager (shell open only accepts URLs)
      revealItemInDir(asset.path ?? asset.channelFiles[0].path);
    }
    ctxMenu.hidden = true;
  });
});

// === Progress in Title Bar ===
function setTitleProgress(percent, stage) {
  if (percent === null) {
    setWindowTitleStatus(stage);
  } else if (percent >= 0 && percent < 100) {
    setWindowTitleStatus(`${stage} ${Math.round(percent)}%`);
  } else {
    setWindowTitleStatus("");
  }
}

// === Asset Filter ===
document.getElementById("asset-filter")?.addEventListener("input", (e) => {
  const q = e.target.value.toLowerCase();
  document.querySelectorAll("#asset-list .asset-item").forEach(el => {
    const name = el.querySelector(".asset-name")?.textContent?.toLowerCase() || "";
    el.style.display = name.includes(q) ? "" : "none";
  });
});

// === Auto-detect Video Properties (ffprobe) ===
async function probeVideo(path) {
  try {
    const cmd = Command.create("ffprobe", [
      "-v", "quiet", "-print_format", "json",
      "-show_streams", "-show_format", path
    ]);
    const result = await cmd.execute();
    if (result.code !== 0) return null;
    return ffprobeVideoInfo(JSON.parse(result.stdout));
  } catch { return null; }
}


// === Ident library ===
// The library itself lives in the app data dir; this holds only what the panel
// draws and which items the next build joins on, in the order they were dropped.
let libraryItems = [];
const joinedItems = { head: [], tail: [] };
const rebuildJoinedItems = { head: [], tail: [] };
const PROJECT_JOIN_BOXES = "library";
const REBUILD_JOIN_BOXES = "rebuild";
const LIBRARY_KIND_LABELS = {
  "head-ident": "Head ident",
  "tail-ident": "Tail ident",
  "rating-card": "Rating card",
  "anti-piracy": "Anti-piracy",
};

async function refreshLibrary() {
  try {
    libraryItems = await invoke("library_list");
  } catch (e) {
    setStatus(`Library: ${e}`);
    libraryItems = [];
  }
  // an item removed from the library cannot stay attached to the next build
  const names = new Set(libraryItems.map(i => i.name));
  for (const target of [joinedItems, rebuildJoinedItems]) {
    for (const placement of ["head", "tail"]) {
      target[placement] = target[placement].filter(n => names.has(n));
    }
  }
  renderLibrary();
}

function renderLibrary() {
  const list = document.getElementById("library-list");
  if (!list) return;
  if (libraryItems.length === 0) {
    list.innerHTML = '<div class="asset-empty"><p>No idents yet. Import a clip or a card,<br>then drag it into Head or Tail.</p></div>';
  } else {
    list.innerHTML = libraryItems.map(item => `
      <div class="asset-item" data-library-name="${item.name}" draggable="true">
        <span class="asset-icon">\u{1F39E}</span>
        <span class="asset-name" title="${LIBRARY_KIND_LABELS[item.kind] || item.kind}">${item.name}</span>
        <span class="asset-meta">${item.width}\u00d7${item.height} \u00b7 ${item.seconds.toFixed(1)}s \u00b7 ${item.has_audio ? "sound" : "silent"}</span>
        <button class="asset-remove" data-library-remove="${item.name}" title="Remove from the library">\u2715</button>
      </div>
    `).join("");
    list.querySelectorAll(".asset-item").forEach(el => {
      el.addEventListener("dragstart", (e) => {
        e.dataTransfer.setData("text/plain", libraryPayload(el.dataset.libraryName));
        setDragLabel(e, el.dataset.libraryName);
      });
    });
    list.querySelectorAll("[data-library-remove]").forEach(el => {
      el.addEventListener("click", async (e) => {
        e.stopPropagation();
        const name = el.dataset.libraryRemove;
        if (!await tauriConfirm(`Remove "${name}" from the library?`, { title: "Ident library" })) return;
        try {
          await invoke("library_remove", { name });
          setStatus(`Removed ${name} from the library`);
        } catch (err) {
          setStatus(`Library: ${err}`);
        }
        await refreshLibrary();
      });
    });
  }
  renderRebuildLibraryPicker();
  renderJoinedItems(joinedItems, PROJECT_JOIN_BOXES);
  renderJoinedItems(rebuildJoinedItems, REBUILD_JOIN_BOXES);
}

function renderJoinedItems(target, idPrefix) {
  for (const placement of ["head", "tail"]) {
    const box = document.getElementById(`${idPrefix}-${placement}-items`);
    if (!box) continue;
    const names = target[placement];
    box.innerHTML = names.length === 0
      ? '<div class="library-join-empty">Drop items here</div>'
      : names.map((name, index) => `
        <div class="library-chip" draggable="true" data-placement="${placement}" data-index="${index}">
          <span class="library-chip-name">${index + 1}. ${name}</span>
          <button class="asset-remove" data-detach="${placement}:${index}" title="Take off the build">\u2715</button>
        </div>
      `).join("");
    box.querySelectorAll("[data-detach]").forEach(el => {
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        const [from, index] = el.dataset.detach.split(":");
        target[from].splice(parseInt(index), 1);
        renderJoinedItems(target, idPrefix);
      });
    });
    box.querySelectorAll(".library-chip").forEach(chip => {
      chip.addEventListener("dragstart", (e) => {
        e.dataTransfer.setData("text/plain", joinedPayload(chip.dataset.placement, chip.dataset.index));
      });
      // dropping onto a chip puts the dragged item in front of it, which is how
      // a run is reordered
      chip.addEventListener("dragover", (e) => e.preventDefault());
      chip.addEventListener("drop", (e) => {
        e.preventDefault();
        e.stopPropagation();
        dropAndRedraw(target, idPrefix, e.dataTransfer.getData("text/plain"), placement, parseInt(chip.dataset.index));
      });
    });
  }
}

function dropAndRedraw(target, idPrefix, payload, placement, at) {
  dropIntoJoin(target, payload, placement, at);
  renderJoinedItems(target, idPrefix);
}

function wireJoinBoxes(target, idPrefix) {
  for (const placement of ["head", "tail"]) {
    const box = document.getElementById(`${idPrefix}-${placement}-items`);
    box.addEventListener("dragover", (e) => {
      e.preventDefault();
      box.classList.add("drop-target");
    });
    box.addEventListener("dragleave", () => box.classList.remove("drop-target"));
    box.addEventListener("drop", (e) => {
      e.preventDefault();
      box.classList.remove("drop-target");
      dropAndRedraw(target, idPrefix, e.dataTransfer.getData("text/plain"), placement, null);
    });
  }
}

wireJoinBoxes(joinedItems, PROJECT_JOIN_BOXES);
wireJoinBoxes(rebuildJoinedItems, REBUILD_JOIN_BOXES);

function renderRebuildLibraryPicker() {
  const picker = document.getElementById("rebuild-library-item");
  picker.replaceChildren(...libraryItems.map((item) => new Option(item.name, item.name)));
  const empty = libraryItems.length === 0;
  for (const id of ["rebuild-add-head", "rebuild-add-tail"]) document.getElementById(id).disabled = empty;
}

for (const placement of ["head", "tail"]) {
  document.getElementById(`rebuild-add-${placement}`).addEventListener("click", () => {
    const name = document.getElementById("rebuild-library-item").value;
    if (!name) return;
    rebuildJoinedItems[placement].push(name);
    renderJoinedItems(rebuildJoinedItems, REBUILD_JOIN_BOXES);
  });
}

document.getElementById("library-import")?.addEventListener("click", async () => {
  const file = await open({
    filters: [{ name: "Video or image", extensions: ["mov", "mp4", "mkv", "mxf", "avi", "png", "jpg", "jpeg", "tif", "tiff"] }],
  });
  if (!file) return;
  const kind = document.getElementById("library-kind")?.value || "head-ident";
  const hold = parseFloat(document.getElementById("library-hold")?.value);
  const still = await invoke("library_needs_duration", { file });
  if (still && !(hold > 0)) {
    setStatus("A still image has no length of its own: set Hold s before importing it");
    return;
  }
  const name = libraryNameFor(file);
  try {
    const row = await invoke("library_add", { file, name, kind, durationSeconds: still ? hold : null });
    setStatus(`Added ${row.name} to the library`);
  } catch (e) {
    setStatus(`Library: ${e}`);
  }
  await refreshLibrary();
});

// The library names an item by its file, minus the folder, the extension and
// anything a name is not allowed to carry.
function libraryNameFor(path) {
  return path
    .replace(/^.*[/\\]/, "")
    .replace(/\.[^.]*$/, "")
    .replace(/[^A-Za-z0-9 ._-]/g, "-")
    .replace(/^\.+/, "");
}

// === Init ===
renderAssets();
showActiveTimeline();
const buildPanelDefaults = serializeBuildPanel();

function takeProjectDefaultsFromPreferences() {
  const optionValues = PREFERRED_PROJECT_CONTROLS
    .map(([key, id]) => [key, document.getElementById(id)])
    .filter(([, control]) => control.options)
    .map(([key, control]) => [key, [...control.options].map((option) => option.value)]);
  const preferredDefaults = projectDefaultsFromPreferences(getPrefs(), Object.fromEntries(optionValues));
  Object.assign(buildPanelDefaults, preferredDefaults);
  return preferredDefaults;
}

function showProjectTimeline() {
  if (openedPackage) return;
  loadTimelineFromProject(activeTimeline(), assetById, timelineEditRate());
}

preferencesLoaded.then(() => {
  const preferredDefaults = takeProjectDefaultsFromPreferences();
  for (const [key, id, property] of PREFERRED_PROJECT_CONTROLS) {
    if (key in preferredDefaults) document.getElementById(id)[property] = preferredDefaults[key];
  }
  initProjects({
    wizard: "dcpwizard",
    projectFileVersion: PROJECT_FILE_VERSION,
    projectFileMigrations: PROJECT_FILE_MIGRATIONS,
    applicationName: "DCP Wizard",
    packageNoun: "DCP",
    outputFields: OUTPUT_FIELDS,
    textFields: TEXT_FIELDS,
    defaults: buildPanelDefaults,
    defaultProjectFolder: defaultOutputFolder,
    setProjectTitle,
    setOutputFolder,
    serialize: serializeBuildPanel,
    restore: restoreBuildPanel,
    projectTitle: (form) => form.title?.trim(),
    onQueue: addToPlaylist,
    onRetitle: retitleRecentPackage,
    onDelete: deleteRecentPackage,
    afterRecentRender: applyPreviewSelection,
    setStatus,
  });
});
refreshLibrary();
updateStatusStats();
initPreview();
preferencesLoaded.then(() => initPlayerControlsPanel({ preferences: getPrefs(), save: (controls) => savePrefs({ ...getPrefs(), ...controls }) }));
// wry leaves a macOS WKWebView white until its page paints, whatever the window background
preferencesLoaded.finally(() => getCurrentWindow().show());
watchPreviewShown((path, ended) => {
  previewShownPath = path;
  previewPlaybackEnded = ended;
  previewedClipIndex = path === null ? null : clipIndexShowing(path, previewedClipIndex);
  updateToolbarState();
});
function followPlayingTimeline(position) {
  followTimelinePosition(position);
  if (position !== null && position.seconds !== null) setProjectTimelinePlayhead(frameAtSeconds(activeTimeline(), position.seconds));
}

watchPreviewTimelinePosition(followPlayingTimeline);
initTimeline();
initPlaylist(document.getElementById("playlist"), { loadPackage: previewPackage });
setStatus("Ready");

// === SRT → SMPTE Subtitle Conversion ===
document.getElementById("srt-browse-input")?.addEventListener("click", async () => {
  const path = await open({ filters: [{ name: "Subtitle", extensions: TIMED_TEXT_EXTENSIONS }] });
  if (path) {
    document.getElementById("srt-input").value = path;
    document.getElementById("srt-convert").disabled = false;
  }
});
document.getElementById("srt-browse-output")?.addEventListener("click", async () => {
  const path = await open({ directory: true });
  if (path) document.getElementById("srt-output").value = path;
});
document.getElementById("srt-convert")?.addEventListener("click", async () => {
  const input = document.getElementById("srt-input").value;
  const output = document.getElementById("srt-output").value;
  const lang = document.getElementById("srt-language").value || "en";
  const fps = document.getElementById("srt-framerate").value || String(DEFAULT_FRAMERATE);
  const vposition = document.getElementById("srt-vposition").value;
  if (!input) return;

  const resultsEl = document.getElementById("srt-results");
  resultsEl.textContent = "Converting…";
  resultsEl.classList.add("visible");

  try {
    const outputFile = outputFileInFolder({ folder: output, input, extension: SUBTITLE_CONVERSION_EXTENSION });
    const args = ["subtitle-convert", "-i", input, "-o", outputFile, "-l", lang, "--fps", fps];
    if (vposition) args.push("--vposition", vposition);
    const cmd = Command.sidecar("dcpwizard", args);
    const result = await cmd.execute();
    resultsEl.textContent = result.code === 0
      ? `✓ Conversion complete\n${result.stdout}`
      : `✗ Error:\n${result.stderr || result.stdout}`;
  } catch (e) {
    resultsEl.textContent = `✗ Failed: ${e}`;
  }
});

// === Subtitle Extraction ===
document.getElementById("subextract-browse-dir")?.addEventListener("click", async () => {
  const path = await open({ directory: true });
  if (path) {
    document.getElementById("subextract-input").value = path;
    document.getElementById("subextract-start").disabled = false;
  }
});
document.getElementById("subextract-browse-file")?.addEventListener("click", async () => {
  const path = await open({ filters: [{ name: "Subtitle", extensions: ["xml", "mxf"] }] });
  if (path) {
    document.getElementById("subextract-input").value = path;
    document.getElementById("subextract-start").disabled = false;
  }
});
document.getElementById("subextract-browse-output")?.addEventListener("click", async () => {
  const path = await open({ directory: true });
  if (path) document.getElementById("subextract-output").value = path;
});
document.getElementById("subextract-start")?.addEventListener("click", async () => {
  const input = document.getElementById("subextract-input").value;
  const format = document.getElementById("subextract-format").value;
  let outDir = document.getElementById("subextract-output").value;
  if (!input) return;
  // default the output beside the input when none is chosen
  if (!outDir) outDir = input.replace(/[\\/][^\\/]*$/, "") || input;

  const resultsEl = document.getElementById("subextract-results");
  resultsEl.textContent = "Extracting…";
  resultsEl.classList.add("visible");

  try {
    const output = outDir + "/subtitles." + format;
    const args = ["subtitle-extract", "-i", input, "-o", output];
    const cmd = Command.sidecar("dcpwizard", args);
    const result = await cmd.execute();
    resultsEl.textContent = result.code === 0
      ? `✓ Extracted to ${output}\n${result.stdout}`
      : `✗ Error:\n${result.stderr || result.stdout}`;
  } catch (e) {
    resultsEl.textContent = `✗ Failed: ${e}`;
  }
});

// === Subtitle Burn-in ===
const BURN_IN_TOOL_SUBTITLE_EXTENSIONS = ["srt", "ass", "ssa", "vtt", "xml", "mxf"];
document.getElementById("burnin-browse-video")?.addEventListener("click", async () => {
  const path = await open({ filters: [{ name: "Video", extensions: ["mp4", "mkv", "mov", "mxf"] }] });
  if (path) {
    document.getElementById("burnin-video").value = path;
    updateBurninBtn();
  }
});
document.getElementById("burnin-browse-sub")?.addEventListener("click", async () => {
  const path = await open({ filters: [{ name: "Subtitle", extensions: BURN_IN_TOOL_SUBTITLE_EXTENSIONS }] });
  if (path) {
    document.getElementById("burnin-sub").value = path;
    updateBurninBtn();
  }
});
document.getElementById("burnin-browse-output")?.addEventListener("click", async () => {
  const path = await open({ directory: true });
  if (path) document.getElementById("burnin-output").value = path;
});
function updateBurninBtn() {
  const v = document.getElementById("burnin-video").value;
  const s = document.getElementById("burnin-sub").value;
  document.getElementById("burnin-start").disabled = !(v && s);
}
document.getElementById("burnin-start")?.addEventListener("click", async () => {
  const video = document.getElementById("burnin-video").value;
  const sub = document.getElementById("burnin-sub").value;
  const output = document.getElementById("burnin-output").value;
  if (!video || !sub) return;

  const resultsEl = document.getElementById("burnin-results");
  resultsEl.textContent = "Burning in subtitles…";
  resultsEl.classList.add("visible");

  try {
    const outputFile = outputFileInFolder({ folder: output, input: video, nameParts: [BURN_IN_NAME_PART], extension: BURN_IN_EXTENSION });
    const args = ["burnin", "-i", video, "-s", sub, "-o", outputFile, "--progress"];
    const result = await runWithProgress(Command.sidecar("dcpwizard", args), ({ text }) => { resultsEl.textContent = text; });
    resultsEl.textContent = result.code === 0
      ? `✓ Burn-in complete\n${result.stdout}`
      : `✗ Error:\n${result.stderr || result.stdout}`;
  } catch (e) {
    resultsEl.textContent = `✗ Failed: ${e}`;
  }
});

// === Target Conversion (Scale/Crop/Letterbox) ===
document.getElementById("convert-browse-input")?.addEventListener("click", async () => {
  const path = await open({ filters: [
    { name: "Video", extensions: ["mp4", "mkv", "mov", "mxf"] },
    { name: "All", extensions: ["*"] }
  ]});
  if (path) {
    document.getElementById("convert-input").value = path;
    document.getElementById("convert-start").disabled = false;
  }
});
document.getElementById("convert-browse-output")?.addEventListener("click", async () => {
  const path = await open({ directory: true });
  if (path) document.getElementById("convert-output").value = path;
});
document.getElementById("convert-start")?.addEventListener("click", async () => {
  const input = document.getElementById("convert-input").value;
  const container = document.getElementById("convert-container").value;
  const method = document.getElementById("convert-method").value;
  const output = document.getElementById("convert-output").value;
  if (!input) return;

  const resultsEl = document.getElementById("convert-results");
  resultsEl.textContent = "Converting…";
  resultsEl.classList.add("visible");

  try {
    const outputFile = outputFileInFolder({ folder: output, input, nameParts: [container], extension: TARGET_CONVERSION_EXTENSION });
    const args = ["convert", "-i", input, "-t", container, "-m", method, "-o", outputFile];
    const cmd = Command.sidecar("dcpwizard", args);
    const result = await cmd.execute();
    resultsEl.textContent = result.code === 0
      ? `✓ Conversion complete\n${result.stdout}`
      : `✗ Error:\n${result.stderr || result.stdout}`;
  } catch (e) {
    resultsEl.textContent = `✗ Failed: ${e}`;
  }
});

// === Re-ingest Package (rebuild ASSETMAP/PKL) ===
document.getElementById("ingest-browse-dir")?.addEventListener("click", async () => {
  const path = await open({ directory: true });
  if (path) {
    document.getElementById("ingest-dir").value = path;
    document.getElementById("ingest-start").disabled = false;
  }
});
document.getElementById("ingest-start")?.addEventListener("click", async () => {
  const dir = document.getElementById("ingest-dir").value;
  if (!dir) return;

  const resultsEl = document.getElementById("ingest-results");
  resultsEl.textContent = "Rebuilding ASSETMAP and PKL…";
  resultsEl.classList.add("visible");

  try {
    const signerArgs = packageSignerArgs({
      signingCert: document.getElementById("set-signing-cert")?.value || null,
      signingKey: document.getElementById("set-signing-key")?.value || null,
      signingChain: signingChainFrom(getPrefs()),
    });
    const cmd = Command.sidecar("dcpwizard", ["ingest-package", dir, ...signerArgs]);
    const result = await cmd.execute();
    resultsEl.textContent = result.code === 0
      ? `✓ Repackaged\n${result.stdout}`
      : `✗ Error:\n${result.stderr || result.stdout}`;
  } catch (e) {
    resultsEl.textContent = `✗ Failed: ${e}`;
  }
});
