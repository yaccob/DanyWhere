// The address of a provider of one's own, as "Add to Text" and "Add to
// Context" see it: one with a password or a key in it is a secret.
import { describe, expect, test } from "bun:test";
import { fireEvent, screen } from "@testing-library/react";
import { ownSelection } from "@/lib/ownSelection";
import { renderPage } from "@/test/render";
import { BaseUrlField } from "./BaseUrlField";

describe("BaseUrlField", () => {
  test("an address is given away, but none that carries a password or a key", async () => {
    const address = "https://api.example.com/v1";
    await renderPage(
      <BaseUrlField value={address} onBlur={() => {}} disabled={false} />,
    );
    const field = screen.getByRole("textbox") as HTMLInputElement;
    field.focus();
    field.select();
    expect(ownSelection()).toEqual({ kind: "selected", text: address });
    for (const value of [
      "https://anna:made-up@api.example.com/v1",
      "https://api.example.com/v1?key=made-up",
    ]) {
      fireEvent.change(field, { target: { value } });
      field.select();
      expect(ownSelection()).toEqual({ kind: "secret" });
    }
  });
});
