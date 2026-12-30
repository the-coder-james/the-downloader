import { describe, expect, it } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import { Thumb } from "./Thumb";
import { fakeBackend } from "../test/backend";

describe("Thumb", () => {
  it("shows the image Rust fetched, as data, after the icon", async () => {
    const backend = fakeBackend({ thumbnail: "data:image/jpeg;base64,/9j/2Q==" });
    const { container } = render(<Thumb url="https://i.test/a.jpg" fallback={<span>icon</span>} />);
    expect(screen.getByText("icon")).toBeTruthy();
    await waitFor(() => expect(container.querySelector("img")?.getAttribute("src")).toBe("data:image/jpeg;base64,/9j/2Q=="));
    expect(backend.argsOf("thumbnail")).toEqual([{ url: "https://i.test/a.jpg" }]);
  });

  it("keeps the icon when the thumbnail can't be fetched, or there is none", async () => {
    fakeBackend({ thumbnail: new Error("not an image") });
    const { container } = render(<Thumb url="https://i.test/b.jpg" fallback={<span>icon</span>} />);
    await new Promise((r) => setTimeout(r, 20));
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("icon")).toBeTruthy();
    render(<Thumb url={null} fallback={<span>none</span>} />);
    expect(screen.getByText("none")).toBeTruthy();
  });
});
