/**
 * Strip HTML tags and control characters from user-provided strings.
 * Provides defense-in-depth against XSS — React already escapes JSX,
 * but we sanitize at the data layer to keep WorkoutLog objects clean.
 */
export function sanitizeText(input: string): string {
  return (
    input
      .replace(/<[^>]*>/g, "") // strip HTML tags
      // eslint-disable-next-line no-control-regex
      .replace(/[\x00-\x08\x0B\x0C\x0E-\x1F\x7F]/g, "")
  ); // strip control chars (preserve \t \n \r)
}
