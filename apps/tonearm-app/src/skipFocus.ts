const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"]), [contenteditable="true"]';

/**
 * Keeps keyboard focus out of an element that is covered but still in the page: when focus
 * lands inside it, it moves on to the next focusable element outside, in the direction the
 * user was tabbing. A cheap stand-in for `inert`, which makes WebKitGTK restyle everything
 * inside, about half a second for a long library.
 */
export function skipFocus(
  covered: HTMLElement,
  event: FocusEvent | { relatedTarget: EventTarget | null },
) {
  const from = event.relatedTarget instanceof Node ? event.relatedTarget : null;
  // Coming from after the element means Shift+Tab: go backwards.
  const backwards =
    !!from &&
    !covered.contains(from) &&
    !!(covered.compareDocumentPosition(from) & Node.DOCUMENT_POSITION_FOLLOWING);
  const outside = [...document.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (el) => !covered.contains(el) && !el.closest("[inert], [hidden], [aria-hidden='true']"),
  );
  const target = backwards
    ? outside
        .filter((el) => covered.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_PRECEDING)
        .at(-1)
    : outside.find((el) => covered.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING);
  if (target) target.focus({ preventScroll: true });
  else if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
}
