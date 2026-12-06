import { test } from "node:test";
import assert from "node:assert/strict";
import { FRESH, nextGender } from "./authorGender.ts";

const run = (events, start = FRESH) => events.reduce(nextGender, start);

test("an unrecognized author starts at Unknown, whatever came before", () => {
  const prev = { gender: "Female", picked: true };
  assert.deepEqual(run([{ kind: "article-start" }, { kind: "lookup", found: null }], prev), FRESH);
});

test("narrating resets the gender and the pick", () => {
  assert.deepEqual(run([{ kind: "pick", gender: "Male" }, { kind: "narrated" }]), FRESH);
});

test("a match fills in the saved gender; a later miss goes back to Unknown", () => {
  const matched = run([{ kind: "lookup", found: "Female" }]);
  assert.deepEqual(matched, { gender: "Female", picked: false });
  // Clean filled in a known author, then the name was edited to an unknown one.
  assert.deepEqual(nextGender(matched, { kind: "lookup", found: null }), FRESH);
});

test("a pick before the name is typed survives a miss and a match", () => {
  const state = run([
    { kind: "pick", gender: "Female" },
    { kind: "lookup", found: null }, // partial name
    { kind: "lookup", found: "Male" }, // full name, saved as Male
  ]);
  assert.deepEqual(state, { gender: "Female", picked: true });
});

test("a new article clears the pick", () => {
  const state = run([
    { kind: "pick", gender: "Female" },
    { kind: "article-start" },
    { kind: "lookup", found: "Male" },
  ]);
  assert.deepEqual(state, { gender: "Male", picked: false });
});
