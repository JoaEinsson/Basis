import { Ellipsis, type LucideIcon } from "lucide-react";
import { useCallback, useRef, useState } from "react";
import { IconButton } from "./Button";
import { MenuItem, MenuSurface } from "./Menu";

export function ActionMenu({
  label,
  items,
}: {
  label: string;
  items: {
    label: string;
    icon: LucideIcon;
    run: () => void;
    disabled?: boolean;
    danger?: boolean;
  }[];
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [position, setPosition] = useState<{ x: number; y: number }>();
  const close = useCallback(() => setPosition(undefined), []);
  return (
    <>
      <IconButton
        ref={trigger}
        aria-haspopup="menu"
        title={label}
        aria-label={label}
        aria-expanded={!!position}
        onClick={(e) => {
          if (position) {
            close();
            return;
          }
          const bounds = e.currentTarget.getBoundingClientRect();
          setPosition({ x: bounds.right, y: bounds.bottom });
        }}
      >
        <Ellipsis size={18} aria-hidden />
      </IconButton>
      {position && (
        <MenuSurface
          trigger={trigger.current}
          ariaLabel={label}
          position={position}
          align="end"
          onClose={close}
        >
          {items.map(({ label, icon: Icon, run, disabled, danger }) => (
            <MenuItem
              key={label}
              disabled={disabled}
              data-danger={danger || undefined}
              onClick={() => {
                close();
                run();
              }}
            >
              <Icon size={16} aria-hidden />
              {label}
            </MenuItem>
          ))}
        </MenuSurface>
      )}
    </>
  );
}
