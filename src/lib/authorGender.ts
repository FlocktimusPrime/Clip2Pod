// The Narrate editor's author gender, as a pure state machine so the rules
// are testable (authorGender.test.mjs, run with `node --test`). Keep this file
// free of runtime imports: Node runs it directly with type stripping.
import type { AuthorGender } from "./types";

export interface GenderState {
  gender: AuthorGender;
  /** The user clicked the gender picker for the current article. */
  picked: boolean;
}

export type GenderEvent =
  /** Paste, fetch or capture put a new article in the editor. */
  | { kind: "article-start" }
  /** The article was queued; the editor clears. */
  | { kind: "narrated" }
  /** The user clicked the gender picker. */
  | { kind: "pick"; gender: AuthorGender }
  /** The author lookup came back: the saved gender, or null for a miss. */
  | { kind: "lookup"; found: AuthorGender | null };

export const FRESH: GenderState = { gender: "Unknown", picked: false };

/** A pick always wins for its article. Otherwise a match fills in the saved
 *  gender and a miss means Unknown, so one article's gender never carries over
 *  to the next. */
export function nextGender(state: GenderState, event: GenderEvent): GenderState {
  switch (event.kind) {
    case "article-start":
    case "narrated":
      return FRESH;
    case "pick":
      return { gender: event.gender, picked: true };
    case "lookup":
      if (state.picked) return state;
      return { gender: event.found ?? "Unknown", picked: false };
  }
}
