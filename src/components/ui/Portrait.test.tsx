import { render, waitFor } from "@testing-library/react";
import { StrictMode } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../../api";
import { resetAssetCache } from "../../lib/assets";
import { Portrait } from "./Portrait";

const assetUrl = vi.mocked(api.assetUrl);
const championNames = vi.mocked(api.championNames);

describe("Portrait", () => {
  beforeEach(() => {
    resetAssetCache();
    assetUrl.mockReset();
    championNames.mockReset();
  });

  it("w StrictMode (podwójne efekty, jak w aplikacji) też przerysowuje po załadowaniu", async () => {
    championNames.mockResolvedValue(new Map([[64, "Lee Sin"]]));
    assetUrl.mockResolvedValue("data:image/png;base64,AAA");
    const { container } = render(
      <StrictMode>
        <Portrait championId={64} />
      </StrictMode>,
    );

    await waitFor(() => expect(container.querySelector(".champ")).toHaveAttribute("data-k", "L"));
    await waitFor(() =>
      expect(container.querySelector(".champ img")).toHaveAttribute("src", "data:image/png;base64,AAA"),
    );
  });

  it("pokazuje literę nazwy postaci, a po pobraniu ikony — obraz", async () => {
    championNames.mockResolvedValue(new Map([[64, "Lee Sin"]]));
    assetUrl.mockResolvedValue("data:image/png;base64,AAA");
    const { container } = render(<Portrait championId={64} />);

    await waitFor(() => expect(container.querySelector(".champ")).toHaveAttribute("data-k", "L"));
    await waitFor(() => expect(container.querySelector(".champ img")).toHaveAttribute("src", "data:image/png;base64,AAA"));
  });

  it("bez klienta League zostaje litera nazwy", async () => {
    championNames.mockResolvedValue(new Map([[145, "Kai'Sa"]]));
    assetUrl.mockRejectedValue(new Error("NotFound"));
    const { container } = render(<Portrait championId={145} size="mini" />);

    await waitFor(() => expect(container.querySelector(".mini")).toHaveAttribute("data-k", "K"));
    await waitFor(() => expect(assetUrl).toHaveBeenCalledWith("champion", 145));
    expect(container.querySelector("img")).toBeNull();
  });

  it("z ikoną przywoływacza bierze ją z klienta, a do tego czasu pokazuje literę nazwy", async () => {
    // Karta w lobby: nie ma jeszcze postaci, portret to ikona przywoływacza.
    assetUrl.mockResolvedValue("data:image/jpeg;base64,AAA");
    const { container } = render(<Portrait iconId={29} initial="Z" />);

    expect(container.querySelector(".champ")).toHaveAttribute("data-k", "Z");
    await waitFor(() =>
      expect(container.querySelector(".champ img")).toHaveAttribute("src", "data:image/jpeg;base64,AAA"),
    );
    expect(assetUrl).toHaveBeenCalledWith("profile", 29);
    expect(assetUrl).not.toHaveBeenCalledWith("champion", expect.anything());
  });

  it("dziesięć portretów tej samej postaci to jedno żądanie", async () => {
    assetUrl.mockResolvedValue("data:image/png;base64,AAA");
    championNames.mockResolvedValue(new Map());

    const { container } = render(
      <div>
        {Array.from({ length: 10 }, (_, index) => (
          <Portrait key={index} championId={22} />
        ))}
      </div>,
    );

    await waitFor(() => expect(container.querySelectorAll("img")).toHaveLength(10));
    expect(assetUrl).toHaveBeenCalledTimes(1);
  });
});
