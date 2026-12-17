import { Checkbox } from '@heroui/react';

/** The box of a task in a list, the same while a document is written and when it is read. */
export function TodoCheckbox({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  /** Left out where the text is only read. */
  onChange?: (checked: boolean) => void;
  label: string;
}) {
  return (
    <Checkbox
      aria-label={label}
      className="absolute top-1 -left-6"
      isSelected={checked}
      isReadOnly={!onChange}
      onChange={onChange}
    >
      <Checkbox.Content>
        <Checkbox.Control>
          <Checkbox.Indicator />
        </Checkbox.Control>
      </Checkbox.Content>
    </Checkbox>
  );
}
