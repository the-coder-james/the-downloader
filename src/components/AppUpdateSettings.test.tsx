// New versions of the app (ADR-0018): announced once, opened only through the app.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AppUpdateSettings } from "./AppUpdateSettings";
import { useApp } from "../store";
import { fakeBackend, settings } from "../test/backend";
import type { AppUpdateStatus } from "../lib/api";

const upToDate: AppUpdateStatus = { current: "0.1.0", latest: null, checkedAt: 1_000, error: null };
const newer = (version: string, checkedAt = 2_000): AppUpdateStatus => ({
  current: "0.1.0",
  latest: { version, url: `https://github.com/the-coder-james/the-downloader/releases/tag/v${version}` },
  checkedAt,
  error: null,
});

beforeEach(() => {
  localStorage.clear();
  useApp.setState({ settings, toasts: [], appUpdate: null });
});

describe("the notice", () => {
  it("is shown once for each new version", () => {
    fakeBackend({});
    const { setAppUpdate } = useApp.getState();
    setAppUpdate(upToDate);
    expect(useApp.getState().toasts).toHaveLength(0);

    setAppUpdate(newer("0.2.0", 2_000));
    setAppUpdate(newer("0.2.0", 3_000));
    expect(useApp.getState().toasts.map((t) => t.text)).toEqual(["The Downloader 0.2.0 is available"]);

    setAppUpdate(newer("0.3.0", 4_000));
    expect(useApp.getState().toasts.map((t) => t.text)).toContain("The Downloader 0.3.0 is available");
    expect(useApp.getState().toasts).toHaveLength(2);
  });

  it("isn't replaced by an older answer", () => {
    fakeBackend({});
    useApp.getState().setAppUpdate(newer("0.2.0", 5_000));
    useApp.getState().setAppUpdate({ ...upToDate, checkedAt: 1_000 });
    expect(useApp.getState().appUpdate?.latest?.version).toBe("0.2.0");
  });

  it("opens the release page through the app, without passing an address", async () => {
    const backend = fakeBackend({});
    useApp.getState().setAppUpdate(newer("0.2.0"));
    useApp.getState().toasts[0].action!.run();
    await vi.waitFor(() => expect(backend.argsOf("open_app_update")).toEqual([{}]));
  });
});

describe("Settings → App version", () => {
  const set = vi.fn();

  it("checks now without a notification and offers the release page", async () => {
    const backend = fakeBackend({ check_app_update: newer("0.2.0") });
    useApp.setState({ appUpdate: upToDate });
    render(<AppUpdateSettings draft={settings} set={set} />);
    expect(screen.getByText("You have the latest version.")).toBeTruthy();

    await userEvent.click(screen.getByRole("button", { name: "Check now" }));
    await screen.findByText("Version 0.2.0 is available.");
    expect(useApp.getState().toasts).toHaveLength(0);

    await userEvent.click(screen.getByRole("button", { name: "Open the release page" }));
    await vi.waitFor(() => expect(backend.argsOf("open_app_update")).toHaveLength(1));
  });

  it("shows a failed check in plain words", () => {
    fakeBackend({});
    useApp.setState({ appUpdate: { ...upToDate, error: "Could not reach GitHub to check for a new version." } });
    render(<AppUpdateSettings draft={settings} set={set} />);
    expect(screen.getByText("Could not reach GitHub to check for a new version.")).toBeTruthy();
  });

  it("can be switched off", async () => {
    fakeBackend({});
    render(<AppUpdateSettings draft={settings} set={set} />);
    await userEvent.click(screen.getByLabelText("Tell me when a new version of The Downloader is out"));
    expect(set).toHaveBeenCalledWith("checkAppUpdates", false);
  });
});
