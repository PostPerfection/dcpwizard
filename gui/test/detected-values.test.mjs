import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { detectedValues, probeMayFill } from "../src/detected-values.js";

const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");

function selectOptionValues(id) {
  const select = new RegExp(`<select id="${id}">([\\s\\S]*?)</select>`).exec(html);
  return [...select[1].matchAll(/<option value="([^"]*)"/g)].map((match) => match[1]);
}

const FRAMERATE_OPTIONS = selectOptionValues("prop-framerate");

const HD_PRORES = { width: 1920, height: 1080, fps: "24000/1001", colorSpace: "bt709", bitRate: 179_000_000 };

const REC709 = { sourceColourspace: "rec709", label: "bt709" };

function detected(probe, colour = REC709) {
  return detectedValues({ width: 1920, height: 1080, fps: "24/1", ...probe }, FRAMERATE_OPTIONS, colour);
}

test("the colour space the tags declare fills the field and its tag goes in the hint", () => {
  const values = detected({}, { sourceColourspace: "rec2020", label: "bt2020" });
  assert.equal(values.sourceColourspace, "rec2020");
  assert.ok(values.hint.includes("bt2020"), values.hint);
  assert.ok(!values.hint.includes("gamma"), values.hint);
});

test("a clip with no colour tags leaves the colour space alone and says so", () => {
  const values = detected({}, { sourceColourspace: null, label: "colour space not declared" });
  assert.equal(values.sourceColourspace, null);
  assert.ok(values.hint.includes("colour space not declared"), values.hint);
});

test("a whole frame rate picks its option and an NTSC rate picks the rate it is packaged at", () => {
  assert.equal(detected({ fps: "25/1" }).framerate, "25");
  assert.equal(detected({ fps: "24000/1001" }).framerate, "24");
  assert.equal(detected({ fps: "30000/1001" }).framerate, "30");
  assert.equal(detected({ fps: "48000/1001" }).framerate, "48");
  assert.equal(detected({ fps: "60000/1001" }).framerate, "60");
  assert.equal(detected({ fps: "120000/1001" }).framerate, null);
});

test("the hint lists size, rate, colour and bit rate", () => {
  assert.equal(
    detectedValues(HD_PRORES, FRAMERATE_OPTIONS, REC709).hint,
    "From the source: 1920x1080, 23.976 fps, bt709, 179 Mbit/s. A dashed blue edge marks each field it filled. Edit any field to override. The tags never give the gamma, so pick Rec. 709, BT.1886 gamma 2.4 for a grade made on a BT.1886 monitor.",
  );
});

test("the hint leaves out a bit rate the source does not carry", () => {
  assert.equal(
    detected({ colorSpace: "bt709", bitRate: null }).hint,
    "From the source: 1920x1080, 24 fps, bt709. A dashed blue edge marks each field it filled. Edit any field to override. The tags never give the gamma, so pick Rec. 709, BT.1886 gamma 2.4 for a grade made on a BT.1886 monitor.",
  );
});

test("a probe fills a field at its default or one it filled before", () => {
  const untouched = { detected: false, profileDriven: false, edited: false, atDefault: true };
  assert.equal(probeMayFill(untouched), true);
  assert.equal(probeMayFill({ ...untouched, atDefault: false, detected: true }), true);
});

test("a probe never fills an edited, profile-set or restored field", () => {
  const untouched = { detected: false, profileDriven: false, edited: false, atDefault: true };
  assert.equal(probeMayFill({ ...untouched, edited: true }), false);
  assert.equal(probeMayFill({ ...untouched, profileDriven: true }), false);
  assert.equal(probeMayFill({ ...untouched, atDefault: false }), false);
});
