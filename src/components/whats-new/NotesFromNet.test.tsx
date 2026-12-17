// DanyWhere: notes of a newer version, which come from the net before the
// update. They stay text: raw HTML is dropped, there are no pictures, and a
// link is one only where it goes to DanyWhere's repository or manual.
import { describe, expect, test } from "bun:test";
import { render } from "@testing-library/react";
import { press } from "@/test/render";
import { ipcCalls } from "@/test/tauri-mock";
import { visibleText } from "@/test/visible";
import { MarkdownContent, NotesFromNet } from "./MarkdownContent";
import { isOurLink } from "./ourLinks";

/** The addresses the default browser was asked to open. */
const openedInBrowser = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

/** The addresses of the links drawn. */
const links = (container: HTMLElement): string[] =>
  [...container.querySelectorAll("a")].map((a) => a.getAttribute("href") ?? "");

describe("notes from the net", () => {
  test("drop raw HTML and keep the text around it", () => {
    const { container } = render(
      <NotesFromNet
        markdown={
          'Before <script>alert("x")</script> <b onclick="steal()">bold</b> after\n\n<iframe src="https://evil.example"></iframe>\n\n<img src="https://evil.example/x.png">'
        }
      />,
    );
    expect(container.querySelectorAll("script, b, iframe, img")).toHaveLength(
      0,
    );
    expect(container.innerHTML.includes("onclick")).toBe(false);
    expect(visibleText(container).includes("Before")).toBe(true);
    expect(visibleText(container).includes("after")).toBe(true);
  });

  test("show no picture, not even one of ours", () => {
    const { container } = render(
      <NotesFromNet
        markdown={
          "![a picture](/release-notes/0.7.0/history-versions.webp)\n\n![another](https://github.com/yaccob/DanyWhere/raw/main/x.png)\n\nText"
        }
      />,
    );
    expect(container.querySelectorAll("img")).toHaveLength(0);
    expect(visibleText(container).includes("Text")).toBe(true);
  });

  test("show a javascript: link as plain text", async () => {
    const { container } = render(
      <NotesFromNet markdown={"[Click me](javascript:alert(1)) now"} />,
    );
    expect(links(container)).toEqual([]);
    expect(visibleText(container).includes("Click me now")).toBe(true);
    expect(container.innerHTML.includes("javascript")).toBe(false);
  });

  test("show a link to anybody else as plain text", () => {
    const { container } = render(
      <NotesFromNet
        markdown={[
          "[elsewhere](https://evil.example/DanyWhere)",
          "[a fork](https://github.com/someone/DanyWhere)",
          "[a lookalike](https://github.com/yaccob/DanyWhereEvil)",
          "[plain http](http://github.com/yaccob/DanyWhere)",
          "[mail](mailto:a@example.com)",
        ].join("\n\n")}
      />,
    );
    expect(links(container)).toEqual([]);
    for (const text of [
      "elsewhere",
      "a fork",
      "a lookalike",
      "plain http",
      "mail",
    ]) {
      expect(visibleText(container).includes(text)).toBe(true);
    }
  });

  test("keep a link to our repository and our manual, opened in the browser", async () => {
    const ours = "https://github.com/yaccob/DanyWhere/releases/tag/v0.10.1";
    const manual = "https://yaccob.github.io/DanyWhere/de/";
    const { container } = render(
      <NotesFromNet
        markdown={`[the release](${ours}) and [the manual](${manual})`}
      />,
    );
    expect(links(container)).toEqual([ours, manual]);
    await press(container.querySelector("a")!);
    expect(openedInBrowser()).toEqual([ours]);
  });

  test("keep the text of an element they don't draw", () => {
    // A later version's notes may use what this build doesn't draw.
    const { container } = render(
      <NotesFromNet
        markdown={[
          "#### A small heading",
          "###### A smaller one",
          "![a picture that shows the overlay](https://github.com/yaccob/DanyWhere/raw/main/x.png)",
        ].join("\n\n")}
      />,
    );
    expect(container.querySelectorAll("h4, h5, h6, img")).toHaveLength(0);
    for (const text of [
      "A small heading",
      "A smaller one",
      "a picture that shows the overlay",
    ]) {
      expect([text, visibleText(container).includes(text)]).toEqual([
        text,
        true,
      ]);
    }
  });

  test("show an address in angle brackets to anybody else as plain text", () => {
    const { container } = render(
      <NotesFromNet markdown={"See <https://evil.example/page> now"} />,
    );
    expect(links(container)).toEqual([]);
    expect(visibleText(container).includes("https://evil.example/page")).toBe(
      true,
    );
  });

  test("follow a reference link only to us", () => {
    const { container } = render(
      <NotesFromNet
        markdown={[
          "[elsewhere][far] and [ours][near]",
          "",
          "[far]: https://evil.example/x",
          "[near]: https://github.com/yaccob/DanyWhere/releases",
        ].join("\n")}
      />,
    );
    expect(links(container)).toEqual([
      "https://github.com/yaccob/DanyWhere/releases",
    ]);
    expect(visibleText(container).includes("elsewhere")).toBe(true);
  });

  test("show addresses that climb or leave out the scheme as plain text", () => {
    const { container } = render(
      <NotesFromNet
        markdown={[
          "[no scheme](//evil.example/yaccob/DanyWhere)",
          "[climbing](https://github.com/yaccob/DanyWhere/%2e%2e/%2e%2e/evil)",
          "[escaped slash](https://github.com/yaccob/DanyWhere/..%2F..%2Fevil)",
        ].join("\n\n")}
      />,
    );
    expect(links(container)).toEqual([]);
    for (const text of ["no scheme", "climbing", "escaped slash"]) {
      expect(visibleText(container).includes(text)).toBe(true);
    }
  });

  test("leave the notes that come with the app as they were", () => {
    const { container } = render(
      <MarkdownContent
        markdown={
          "[elsewhere](https://example.com/page)\n\n![a picture](/release-notes/0.7.0/history-versions.webp)"
        }
      />,
    );
    expect(links(container)).toEqual(["https://example.com/page"]);
    expect(container.querySelectorAll("img")).toHaveLength(1);
  });
});

describe("our links", () => {
  test("are https addresses of our repository and our manual", () => {
    for (const url of [
      "https://github.com/yaccob/DanyWhere",
      "https://github.com/yaccob/DanyWhere/",
      "https://github.com/yaccob/DanyWhere/issues?q=x#y",
      "https://GITHUB.com/yaccob/DanyWhere/releases",
      "https://yaccob.github.io/DanyWhere/",
      "https://yaccob.github.io/DanyWhere/fr/troubleshooting/linux/",
    ]) {
      expect([url, isOurLink(url)]).toEqual([url, true]);
    }
  });

  test("are nothing else", () => {
    for (const url of [
      "http://github.com/yaccob/DanyWhere",
      "https://github.com/yaccob/DanyWhereX",
      "https://github.com/yaccob/DanyWhere/../evil",
      "https://github.com/yaccob/DanyWhere/%2e%2e/evil",
      "https://github.com/yaccob/DanyWhere/%2E%2E/%2E%2E/evil",
      "https://github.com/yaccob/DanyWhere/..%2F..%2Fevil",
      "https://github.com/yaccob/DanyWhere/..%2f..%2fevil",
      "https://github.com/yaccob/DanyWhere/x%2Fy",
      "https://github.com/yaccob/DanyWhere/..%5C..%5Cevil",
      "https://github.com/yaccob/DanyWhere/%2e%2e%2f%2e%2e%2fevil",
      "https://github.com/yaccob/DanyWhere\\..\\evil",
      "//github.com/yaccob/DanyWhere",
      "https://github.com/yaccob",
      "https://github.com.evil.example/yaccob/DanyWhere",
      "https://user@github.com/yaccob/DanyWhere",
      "https://github.com:8443/yaccob/DanyWhere",
      "https://yaccob.github.io/Other/",
      "https://raw.githubusercontent.com/yaccob/DanyWhere/main/x",
      "/manual/de/",
      "javascript:alert(1)",
      "data:text/html,<script>alert(1)</script>",
      "",
    ]) {
      expect([url, isOurLink(url)]).toEqual([url, false]);
    }
  });
});
