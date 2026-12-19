import { pulledUpRate } from "./source-rate.js";

const BITS_PER_MEGABIT = 1_000_000;
const FRAME_RATE_DECIMALS = 3;
const BIT_RATE_DECIMALS = 1;

function framesPerSecond(rate) {
  const [numerator, denominator] = String(rate ?? "").split("/").map(Number);
  if (!numerator || !denominator) return null;
  return numerator / denominator;
}

function detectedFramerate(rate, framerateOptions) {
  const whole = /^(\d+)\/1$/.exec(rate ?? "");
  const dcpRate = whole ? Number(whole[1]) : pulledUpRate(rate);
  if (!dcpRate) return null;
  return framerateOptions.find((option) => parseInt(option) === dcpRate) ?? null;
}

function decimal(value, decimals) {
  return String(Number(value.toFixed(decimals)));
}

// no colour tag tells a gamma 2.2 grade from a BT.1886 one
const REC709_GAMMA_NOTE =
  " The tags never give the gamma, so pick Rec. 709, BT.1886 gamma 2.4 for a grade made on a BT.1886 monitor.";

function sourceSummary(probe, colour) {
  const parts = [`${probe.width}x${probe.height}`];
  const fps = framesPerSecond(probe.fps);
  if (fps) parts.push(`${decimal(fps, FRAME_RATE_DECIMALS)} fps`);
  parts.push(colour.label);
  if (probe.bitRate) parts.push(`${decimal(probe.bitRate / BITS_PER_MEGABIT, BIT_RATE_DECIMALS)} Mbit/s`);
  const gammaNote = colour.sourceColourspace === "rec709" ? REC709_GAMMA_NOTE : "";
  return `From the source: ${parts.join(", ")}. A dashed blue edge marks each field it filled. Edit any field to override.${gammaNote}`;
}

// bandwidth is the encode target, not the source's bit rate
export function detectedValues(probe, framerateOptions, colour) {
  return {
    framerate: detectedFramerate(probe.fps, framerateOptions),
    sourceColourspace: colour.sourceColourspace,
    hint: sourceSummary(probe, colour),
  };
}

export function probeMayFill({ detected, profileDriven, edited, atDefault }) {
  return !profileDriven && !edited && (detected || atDefault);
}

export function autoResolutionLabel([width, height]) {
  return `Auto (${width}×${height})`;
}
