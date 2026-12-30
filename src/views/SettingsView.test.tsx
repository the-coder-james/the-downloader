// Settings (QA plan T-26): what Save sends.
import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { SettingsView } from "./SettingsView";
import { useApp } from "../store";
import { fakeBackend, settings } from "../test/backend";
import type { Settings } from "../lib/api";

beforeEach(() => {
  useApp.setState({ settings, toasts: [], tools: [], blocker: null });
});

describe("Save changes", () => {
  it("is off until something changes", () => {
    fakeBackend({});
    render(<SettingsView />);
    expect((screen.getByRole("button", { name: "Save changes" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("sends a clean list of sites to allow ads on", async () => {
    const backend = fakeBackend({ save_settings: (a: Record<string, unknown>) => a.settings, tool_status: { tools: [] } });
    render(<SettingsView />);
    const box = screen.getByLabelText("Allow ads on");
    await userEvent.type(box, "  news.example \n\n video.example  ");
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await vi.waitFor(() => expect(backend.argsOf("save_settings")).toHaveLength(1));
    expect((backend.argsOf("save_settings")[0].settings as Settings).adAllowlist).toEqual(["news.example", "video.example"]);
    await vi.waitFor(() => expect(useApp.getState().toasts.map((t) => t.text)).toContain("Settings saved"));
  });

  it("sends the sites allowed to open pop-ups", async () => {
    const backend = fakeBackend({ save_settings: (a: Record<string, unknown>) => a.settings, tool_status: { tools: [] } });
    render(<SettingsView />);
    await userEvent.type(screen.getByLabelText("Allow pop-ups on"), "tickets.test\n\n bank.test ");
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await vi.waitFor(() => expect(backend.argsOf("save_settings")).toHaveLength(1));
    expect((backend.argsOf("save_settings")[0].settings as Settings).popupAllowlist).toEqual(["tickets.test", "bank.test"]);
  });

  it("switches the interface language when saved", async () => {
    const backend = fakeBackend({ save_settings: (a: Record<string, unknown>) => a.settings, tool_status: { tools: [] } });
    render(<SettingsView />);
    await userEvent.selectOptions(screen.getByLabelText("Interface language"), "ja");
    expect(document.documentElement.lang).not.toBe("ja");
    await userEvent.click(screen.getByRole("button", { name: "Save changes" }));
    await vi.waitFor(() => expect(document.documentElement.lang).toBe("ja"));
    expect(backend.argsOf("set_ui_language")).toEqual([{ language: "ja" }]);
  });
});
