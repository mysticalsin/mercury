// A date field reports a new day after every digit typed into it. A typed day is saved when the
// field is left or on Enter, never in the middle of typing. A day picked from the calendar is saved
// at once. While a day is being typed the field is marked, and the page is not painted over it.
export function dayTyped(type: string, field: HTMLInputElement, key: string | undefined, save: (day: string) => void) {
  if (type === "keydown") {
    if (key === "Tab") return;
    if (key !== "Enter") return void (field.dataset.typing = "1");
    delete field.dataset.typing;
  } else if (type === "focusout") {
    if (!field.dataset.typing) return;
    delete field.dataset.typing;
  } else if (field.dataset.typing) return;
  const day = field.value;
  // Half a date reads as empty, and a year on its way to being typed as 0002.
  if (day === field.defaultValue || field.validity.badInput || (day && day < "1970")) return;
  field.defaultValue = day;
  save(day);
}
