import { afterEach, describe, expect, it, vi } from "vitest";
import { openGoogleOAuthPopup } from "./oauth";

describe("openGoogleOAuthPopup", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("opens the OAuth URL in a closeable popup", () => {
    const focus = vi.fn();
    const popup = { focus } as unknown as Window;
    const open = vi.spyOn(window, "open").mockReturnValue(popup);
    const preventDefault = vi.fn();
    const event = {
      preventDefault,
      currentTarget: {
        href: "http://localhost:8000/api/v1/oauth/google/start",
      },
    } as unknown as React.MouseEvent<HTMLAnchorElement>;

    openGoogleOAuthPopup(event);

    expect(preventDefault).toHaveBeenCalledOnce();
    expect(open).toHaveBeenCalledWith(
      "http://localhost:8000/api/v1/oauth/google/start",
      "google-oauth",
      expect.stringMatching(
        /^popup=yes,width=520,height=720,left=\d+,top=\d+,resizable=yes,scrollbars=yes$/,
      ),
    );
    expect(focus).toHaveBeenCalledOnce();
  });
});
