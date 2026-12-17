/** The host of a link for display (`ci.example.com`), or the text itself when it is no address. */
export function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}
