// The Downloads view (QA plan T-23): actions racing with job updates, status
// lines and which buttons each job gets.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueueView } from "./QueueView";
import { useApp } from "../store";
import { deferred, fakeBackend, job } from "../test/backend";
import type { JobInfo } from "../lib/api";

beforeEach(() => {
  useApp.setState({ jobs: {}, toasts: [] });
});

function show(...jobs: JobInfo[]) {
  useApp.setState({ jobs: Object.fromEntries(jobs.map((j) => [j.id, j])) });
  render(<QueueView />);
}

const row = (title: string) => screen.getByTitle(title).closest("li")!;

describe("Clear finished", () => {
  it("keeps updates that arrive during the call", async () => {
    const call = deferred<null>();
    fakeBackend({ clear_finished: () => call.promise });
    show(
      job({ id: "old", rev: 1, title: "Old", status: "done", createdAt: 1 }),
      job({ id: "running", rev: 2, title: "Running", status: "downloading", createdAt: 2 }),
    );
    await userEvent.click(screen.getByRole("button", { name: /Clear finished/ }));
    // Meanwhile: the running job finishes, and a new one is queued.
    act(() => {
      useApp.getState().upsertJob(job({ id: "running", rev: 3, title: "Running", status: "done", createdAt: 2 }));
      useApp.getState().upsertJob(job({ id: "new", rev: 4, title: "New", status: "queued", createdAt: 3 }));
    });
    await act(async () => call.resolve(null));
    await vi.waitFor(() => expect(useApp.getState().jobs.old).toBeUndefined());
    expect(useApp.getState().jobs.running.status).toBe("done");
    expect(useApp.getState().jobs.new.status).toBe("queued");
  });
});

describe("Retry", () => {
  it("keeps the new job's own update when it arrives before the answer", async () => {
    const call = deferred<JobInfo>();
    fakeBackend({ retry_download: () => call.promise });
    show(job({ id: "x", rev: 1, title: "Clip", status: "error", error: "Network problem." }));
    await userEvent.click(within(row("Clip")).getByRole("button", { name: "Retry" }));
    act(() => useApp.getState().upsertJob(job({ id: "n", rev: 50, title: "Clip", status: "error", error: "Still failing" })));
    await act(async () => call.resolve(job({ id: "n", rev: 10, title: "Clip", status: "queued" })));
    await vi.waitFor(() => expect(useApp.getState().jobs.x).toBeUndefined());
    expect(useApp.getState().jobs.n).toMatchObject({ status: "error", error: "Still failing" });
  });
});

describe("status lines", () => {
  it("say what each job is doing", () => {
    const now = Date.now();
    show(
      job({ id: "s", title: "Scheduled", status: "queued", startAt: now + 15 * 60_000 + 5_000, createdAt: 1 }),
      job({ id: "w", title: "Waiting", status: "queued", createdAt: 2 }),
      job({ id: "l", title: "Live", status: "downloading", live: true, recordingSince: now - 65_000, downloadedBytes: 2048, createdAt: 3 }),
      job({ id: "b", title: "Blob", status: "downloading", blob: true, totalBytes: null, downloadedBytes: 1536, createdAt: 4 }),
      job({ id: "p", title: "Processing", status: "processing", stage: "Joining video and audio", createdAt: 5 }),
      job({ id: "e", title: "Failed", status: "error", error: "Not found (404).", errorDetail: "HTTP Error 404", createdAt: 6 }),
    );
    expect(row("Scheduled").textContent).toMatch(/Starts at .+ \(in 15 min\)/);
    expect(row("Waiting").textContent).toContain("Waiting for a free slot");
    expect(row("Live").textContent).toContain("Recording live · 1:05 · 2.0 KB");
    expect(row("Blob").textContent).toContain("From the page · 1.5 KB");
    expect(row("Processing").textContent).toContain("Joining video and audio");
    expect(row("Failed").textContent).toContain("Not found (404).");
    expect(within(row("Failed")).getByText("What yt-dlp said")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Downloads" }).nextElementSibling?.textContent).toBe("5 in progress · 1 finished");
  });
});

describe("scheduled downloads", () => {
  it("count down to their start", () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    try {
      show(job({ id: "s", title: "Later", status: "queued", startAt: Date.now() + 15 * 60_000 + 5_000 }));
      expect(row("Later").textContent).toContain("(in 15 min)");
      act(() => vi.advanceTimersByTime(5 * 60_000));
      expect(row("Later").textContent).toContain("(in 10 min)");
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("buttons", () => {
  it("fit each job", () => {
    show(
      job({ id: "r", title: "Recording", status: "downloading", live: true, createdAt: 1 }),
      job({ id: "d", title: "Downloading", status: "downloading", createdAt: 2 }),
      job({ id: "f", title: "Saved", status: "done", filePath: "/Users/you/Downloads/a.mp4", createdAt: 3 }),
      job({ id: "bl", title: "Page copy", status: "error", blob: true, createdAt: 4 }),
      job({ id: "c", title: "Stopped clip", status: "cancelled", createdAt: 5 }),
    );
    const names = (title: string) => within(row(title)).queryAllByRole("button").map((b) => b.getAttribute("aria-label") ?? b.textContent?.trim());
    expect(names("Recording")).toEqual(["Stop and save", "Cancel and discard the recording"]);
    expect(names("Downloading")).toEqual(["Cancel"]);
    expect(names("Saved")).toEqual(["Open", "Show in folder", "Remove from list"]);
    expect(names("Page copy")).toEqual(["Remove from list"]);
    expect(names("Stopped clip")).toEqual(["Retry", "Remove from list"]);
  });
});
