// Starting a job from the pick dialog or the other engine (QA plan T-24): the
// job's own update can arrive before the command's answer, and must win.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { PickDialog } from "./PickDialog";
import { OtherEngine } from "./OtherEngine";
import { useApp } from "../store";
import { deferred, fakeBackend, job } from "../test/backend";
import type { JobInfo, PickedVideo, ToolInfo } from "../lib/api";

const picked: PickedVideo = {
  pageUrl: "https://site.test/watch/1",
  pageTitle: "Clip",
  frameUrl: "https://site.test/watch/1",
  directUrl: null,
  isBlob: true,
  width: null,
  height: null,
  duration: null,
  candidates: [],
  blobUrl: "blob:https://site.test/0b1c",
  mseUrl: "blob:https://site.test/9a8b",
  tab: "tab-1",
};

beforeEach(() => {
  useApp.setState({ jobs: {}, toasts: [], picked: null, drmPages: [] });
});

/** Clicks `button`, delivers the job's newer update, then the command's older answer. */
async function startRacing(command: string, button: RegExp) {
  const answer = deferred<JobInfo>();
  fakeBackend({ [command]: () => answer.promise, probe: () => new Promise(() => {}) });
  await userEvent.click(screen.getByRole("button", { name: button }));
  act(() => useApp.getState().upsertJob(job({ id: "k", rev: 9, status: "done", filePath: "/Users/you/Downloads/Clip.mp4" })));
  await act(async () => answer.resolve(job({ id: "k", rev: 3, status: "downloading", stage: "Receiving the file from the page" })));
  await vi.waitFor(() => expect(useApp.getState().toasts.length).toBeGreaterThan(0));
  return useApp.getState().jobs.k;
}

describe("the pick dialog", () => {
  it("keeps a saved-from-the-page job that finished before the answer", async () => {
    useApp.setState({ picked });
    render(<PickDialog />);
    expect(await startRacing("blob_save", /Save it from the page/)).toMatchObject({ status: "done", rev: 9 });
    expect(useApp.getState().picked).toBeNull();
  });

  it("keeps a recording that moved on before the answer", async () => {
    useApp.setState({ picked });
    render(<PickDialog />);
    expect(await startRacing("mse_record_start", /Record from the player/)).toMatchObject({ status: "done", rev: 9 });
  });
});

describe("the other engine", () => {
  it("keeps a download that moved on before the answer", async () => {
    const nre: ToolInfo = {
      name: "N_m3u8DL-RE", path: "/usr/local/bin/N_m3u8DL-RE", version: "0.6.0", required: false, purpose: "", source: "system",
      canManage: true, managed: false, updateAvailable: false, checkedAt: null, installing: false, tooOld: false,
    };
    useApp.setState({ tools: [nre], toolProgress: {} });
    render(<OtherEngine url="https://cdn.test/master.m3u8" referer={null} title="Clip" />);
    expect(await startRacing("start_download", /Download with N_m3u8DL-RE/)).toMatchObject({ status: "done", rev: 9 });
  });
});
