// DanyWhere: the badge beside the provider says where that provider runs,
// and nothing of where a dictation's text goes: with a server that does
// the post-processing, the local model on the page gets nothing, and the
// sentence below the provider names the server (`WhereTextGoes`). So no two
// sentences on the page disagree.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { ProviderLocationBadge } from "./ProviderLocationBadge";
import { renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";

const LOCAL = { id: "local", base_url: "http://127.0.0.1:0/v1" };
const OPENAI = { id: "openai", base_url: "https://api.openai.com/v1" };

/** The badge's sentence, which pointing at it shows. */
const hint = () => screen.getByText(/./).getAttribute("title") ?? "";

describe("the badge beside the provider", () => {
  test("the local model: it runs here, and says nothing of the dictations' text", async () => {
    setOsType("linux");
    await renderPage(<ProviderLocationBadge provider={LOCAL} />);
    expect(screen.getByText("On this computer").textContent).toBe(
      "On this computer",
    );
    expect(hint()).toBe(
      "This provider runs on this computer: what it is given doesn't leave it.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("a provider elsewhere: it runs outside, and says nothing of the dictations' text", async () => {
    await renderPage(<ProviderLocationBadge provider={OPENAI} />);
    expect(hint()).toBe(
      "This provider runs outside this computer: what it is given leaves it.",
    );
  });
});
