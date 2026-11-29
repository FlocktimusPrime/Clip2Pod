// Thin typed wrappers over the Tauri IPC commands in src-tauri/src/commands.rs.
// Argument keys are camelCase; Tauri 2 maps them to the snake_case Rust params.

import { invoke } from "@tauri-apps/api/core";
import type {
  AuthorEntry,
  AuthorGender,
  CleanResult,
  ConfigView,
  Extracted,
  FirewallHelp,
  Job,
  JunkMatch,
  LogEntry,
  Theme,
  VoicesView,
} from "./types";

export const cleanText = (text: string) => invoke<CleanResult>("clean_text", { text });

export const findJunk = (text: string, fromLine: number) =>
  invoke<JunkMatch | null>("find_junk", { text, fromLine });

export const getJunkPhrases = () => invoke<string[]>("get_junk_phrases");

export const setJunkPhrases = (phrases: string[]) => invoke<void>("set_junk_phrases", { phrases });

export const defaultJunkPhrases = () => invoke<string[]>("default_junk_phrases");

export const suggestJunk = (text: string) => invoke<string[]>("suggest_junk", { text });

export const listVoices = (refresh: boolean) => invoke<VoicesView>("list_voices", { refresh });

export const setVoiceEnabled = (shortName: string, enabled: boolean) =>
  invoke<void>("set_voice_enabled", { shortName, enabled });

export const enableAllVoices = () => invoke<void>("enable_all_voices");

export const disableAllVoices = () => invoke<void>("disable_all_voices");

export const previewVoice = (shortName: string) =>
  invoke<ArrayBuffer>("preview_voice", { shortName });

export const enqueueGenerate = (
  text: string,
  title: string,
  author: string,
  filenameTitle: string,
  sourceUrl: string | null,
) => invoke<string>("enqueue_generate", { text, title, author, filenameTitle, sourceUrl });

export const getQueue = () => invoke<Job[]>("get_queue");

export const clearPending = () => invoke<void>("clear_pending");

export const stopJob = (jobId: string) => invoke<void>("stop_job", { jobId });

export const retryJob = (id: string) => invoke<void>("retry_job", { id });

export const getLog = (query: string) => invoke<LogEntry[]>("get_log", { query });

export const clearLog = () => invoke<void>("clear_log");

export const getConfig = () => invoke<ConfigView>("get_config");

export const setOutputDir = (dir: string) => invoke<void>("set_output_dir", { dir });

export const setPrefix = (prefix: boolean) => invoke<void>("set_prefix", { prefix });

export const setAuthorGender = (gender: AuthorGender) =>
  invoke<void>("set_author_gender", { gender });

export const lookupAuthorGender = (name: string) =>
  invoke<AuthorGender | null>("lookup_author_gender", { name });

export const listAuthors = () => invoke<AuthorEntry[]>("list_authors");

export const upsertAuthorGender = (name: string, gender: AuthorGender) =>
  invoke<AuthorGender | null>("upsert_author_gender", { name, gender });

export const renameAuthor = (oldName: string, newName: string) =>
  invoke<void>("rename_author", { old: oldName, new: newName });

export const deleteAuthor = (name: string) => invoke<void>("delete_author", { name });

export const mergeAuthors = (primary: string, other: string) =>
  invoke<void>("merge_authors", { primary, other });

export const setTheme = (theme: Theme) => invoke<void>("set_theme", { theme });

export const setStartMinimized = (minimized: boolean) =>
  invoke<void>("set_start_minimized", { minimized });

export const setLaunchAtStartup = (enabled: boolean) =>
  invoke<void>("set_launch_at_startup", { enabled });

export const extractUrl = (url: string) => invoke<Extracted>("extract_url", { url });

export const feedUrl = () => invoke<string>("feed_url");

/** Rotates the token shared by both feeds; every subscribed device must re-subscribe. */
export const resetFeedUrl = () => invoke<void>("reset_feed_url");

/** Whether the LAN feed server is running. */
export const feedSharing = () => invoke<boolean>("feed_sharing");

export const setFeedSharing = (on: boolean) => invoke<void>("set_feed_sharing", { on });

/** Pairing code the browser extension must send with every capture. */
export const captureToken = () => invoke<string>("capture_token");

/** Issues a new pairing code; installed extensions must be re-paired. */
export const resetCaptureToken = () => invoke<string>("reset_capture_token");

export const episodeCount = () => invoke<number>("episode_count");

export const deleteAllEpisodes = () => invoke<number>("delete_all_episodes");

export const firewallHelp = () => invoke<FirewallHelp>("firewall_help");
