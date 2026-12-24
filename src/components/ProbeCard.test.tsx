// The video card (QA plan T-25): input checks, and the request it sends.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ProbeCard } from "./ProbeCard";
import { useApp } from "../store";
import { fakeBackend, job, settings } from "../test/backend";
import type { FormatInfo, ProbeResult } from "../lib/api";

const fmt = (over: Partial<FormatInfo>): FormatInfo => ({
  id: "x", ext: "mp4", width: null, height: null, fps: null, vcodec: null, acodec: null, filesize: null, tbr: null, abr: null, protocol: null, note: null, kind: "av", language: null, ...over,
});

const result: ProbeResult = {
  sourceUrl: "https://site.test/watch/1",
  referer: null,
  title: "Sunset",
  thumbnail: null,
  duration: 120,
  extractor: "Example",
  webpageUrl: "https://site.test/watch/1",
  uploader: "Studio",
  isLive: false,
  liveFromStart: false,
  playlist: null,
  drmRemoved: false,
  formats: [fmt({ id: "137", height: 1080, vcodec: "avc1", kind: "video" }), fmt({ id: "22", height: 720, vcodec: "avc1", acodec: "mp4a" })],
  subtitles: [],
  audioLanguages: [],
};

/** A datetime-local value, in local time. */
function local(ms: number) {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

const downloadButton = () => screen.getByRole("button", { name: /^(Download|Schedule)$/ });

beforeEach(() => {
  useApp.setState({ settings, toasts: [], jobs: {} });
});

describe("input checks", () => {
  it("explains bad trim times and blocks the download", async () => {
    fakeBackend({});
    render(<ProbeCard result={result} />);
    await userEvent.click(screen.getByRole("button", { name: "More options" }));
    await userEvent.type(screen.getByLabelText("From"), "abc");
    expect(screen.getByText("Use times like 1:30 or 1:02:03")).toBeTruthy();
    expect((downloadButton() as HTMLButtonElement).disabled).toBe(true);
    await userEvent.clear(screen.getByLabelText("From"));
    await userEvent.type(screen.getByLabelText("From"), "0:10");
    await userEvent.type(screen.getByLabelText("To"), "0:05");
    expect(screen.getByText("The end must come after the start")).toBeTruthy();
    await userEvent.clear(screen.getByLabelText("To"));
    await userEvent.type(screen.getByLabelText("To"), "0:20");
    expect(screen.queryByText(/must come after/)).toBeNull();
    expect((downloadButton() as HTMLButtonElement).disabled).toBe(false);
  });

  it("only schedules within the next 30 days", async () => {
    fakeBackend({});
    render(<ProbeCard result={result} />);
    await userEvent.click(screen.getByRole("button", { name: "More options" }));
    const startAt = screen.getByLabelText("Start at");
    fireEvent.change(startAt, { target: { value: local(Date.now() - 3600_000) } });
    expect(screen.getByText("Choose a time in the future")).toBeTruthy();
    fireEvent.change(startAt, { target: { value: local(Date.now() + 40 * 86_400_000) } });
    expect(screen.getByText("Downloads can be scheduled at most 30 days ahead.")).toBeTruthy();
    expect((downloadButton() as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(startAt, { target: { value: local(Date.now() + 2 * 3600_000) } });
    expect(downloadButton().textContent).toContain("Schedule");
    expect((downloadButton() as HTMLButtonElement).disabled).toBe(false);
  });
});

describe("the request", () => {
  it("names an exact video-only format, which then needs audio", async () => {
    const backend = fakeBackend({ start_download: job({ id: "n" }) });
    render(<ProbeCard result={result} />);
    await userEvent.click(screen.getByRole("button", { name: /Choose an exact format/ }));
    await userEvent.click(screen.getByRole("button", { name: /1080p/ }));
    await userEvent.click(downloadButton());
    await vi.waitFor(() => expect(backend.argsOf("start_download")).toHaveLength(1));
    const request = backend.argsOf("start_download")[0].request as Record<string, unknown>;
    expect(request).toMatchObject({ url: "https://site.test/watch/1", formatId: "137", formatNeedsAudio: true, trimStart: null, startAt: null });
    expect(request.quality).toBeUndefined();
    expect(useApp.getState().toasts[0].text).toBe("Added to downloads: Sunset");
  });

  it("sends the preset, trims and live-from-start choices", async () => {
    const backend = fakeBackend({ start_download: job({ id: "n" }) });
    render(<ProbeCard result={{ ...result, isLive: false, liveFromStart: true }} />);
    await userEvent.click(screen.getByRole("radio", { name: "720p" }));
    await userEvent.click(screen.getByLabelText(/Record from the beginning/));
    await userEvent.click(screen.getByRole("button", { name: "More options" }));
    await userEvent.type(screen.getByLabelText("From"), "1:30");
    await userEvent.click(downloadButton());
    await vi.waitFor(() => expect(backend.argsOf("start_download")).toHaveLength(1));
    expect(backend.argsOf("start_download")[0].request).toMatchObject({ quality: "720", formatId: null, liveFromStart: true, trimStart: 90, trimEnd: null, exactCut: false });
  });

  it("offers an exact cut once a part is chosen, and says what the fast cut does", async () => {
    const backend = fakeBackend({ start_download: job({ id: "n" }) });
    render(<ProbeCard result={result} />);
    await userEvent.click(screen.getByRole("button", { name: "More options" }));
    expect(screen.queryByLabelText(/Cut exactly/)).toBeNull();
    await userEvent.type(screen.getByLabelText("From"), "0:01");
    await userEvent.type(screen.getByLabelText("To"), "0:03");
    expect(screen.getByText(/can start a moment early/)).toBeTruthy();
    await userEvent.click(screen.getByLabelText(/Cut exactly/));
    expect(screen.queryByText(/can start a moment early/)).toBeNull();
    await userEvent.click(downloadButton());
    await vi.waitFor(() => expect(backend.argsOf("start_download")).toHaveLength(1));
    expect(backend.argsOf("start_download")[0].request).toMatchObject({ trimStart: 1, trimEnd: 3, exactCut: true });
  });
});
