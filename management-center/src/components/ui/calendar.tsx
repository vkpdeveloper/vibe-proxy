import * as React from 'react';
import { DayPicker, getDefaultClassNames, type DayButton } from 'react-day-picker';
import { HugeiconsIcon } from '@hugeicons/react';
import {
  ArrowDown01Icon,
  ArrowLeft01Icon,
  ArrowRight01Icon,
  ArrowUp01Icon,
} from '@hugeicons/core-free-icons';
import { cn } from '@/lib/utils';
import { Button, buttonVariants } from '@/components/ui/button';

const CHEVRONS = {
  left: ArrowLeft01Icon,
  right: ArrowRight01Icon,
  up: ArrowUp01Icon,
  down: ArrowDown01Icon,
};

/** shadcn's calendar. Days are 32px, or on phones 40px tall and as wide as the space allows. */
function Calendar({
  className,
  classNames,
  components,
  ...props
}: React.ComponentProps<typeof DayPicker>) {
  const defaults = getDefaultClassNames();

  return (
    <DayPicker
      className={cn('[--cell-size:--spacing(8)] max-sm:[--cell-size:--spacing(10)]', className)}
      classNames={{
        root: cn('w-fit max-sm:w-full', defaults.root),
        months: cn('relative flex gap-6', defaults.months),
        month: cn('flex flex-col gap-2 max-sm:w-full', defaults.month),
        nav: cn('absolute inset-x-0 top-0 flex items-center justify-between', defaults.nav),
        button_previous: cn(
          buttonVariants({ variant: 'ghost' }),
          'size-(--cell-size) p-0 aria-disabled:pointer-events-none aria-disabled:opacity-30',
          defaults.button_previous
        ),
        button_next: cn(
          buttonVariants({ variant: 'ghost' }),
          'size-(--cell-size) p-0 aria-disabled:pointer-events-none aria-disabled:opacity-30',
          defaults.button_next
        ),
        month_caption: cn(
          'flex h-(--cell-size) items-center justify-center',
          defaults.month_caption
        ),
        caption_label: cn('text-sm font-medium select-none', defaults.caption_label),
        month_grid: cn('border-collapse max-sm:w-full', defaults.month_grid),
        weekdays: cn('flex', defaults.weekdays),
        weekday: cn(
          'w-(--cell-size) max-sm:w-auto max-sm:flex-1 text-xs leading-6 font-normal text-muted-foreground select-none',
          defaults.weekday
        ),
        week: cn('mt-1 flex', defaults.week),
        day: cn(
          'size-(--cell-size) p-0 text-center select-none max-sm:w-auto max-sm:flex-1',
          defaults.day
        ),
        range_start: cn('rounded-l-md bg-muted-foreground/20', defaults.range_start),
        range_middle: cn('bg-muted-foreground/20', defaults.range_middle),
        range_end: cn('rounded-r-md bg-muted-foreground/20', defaults.range_end),
        disabled: cn('text-muted-foreground opacity-40', defaults.disabled),
        hidden: cn('invisible', defaults.hidden),
        ...classNames,
      }}
      components={{
        Chevron: ({ orientation = 'left' }) => (
          <HugeiconsIcon icon={CHEVRONS[orientation]} className="size-4" strokeWidth={2} />
        ),
        DayButton: CalendarDayButton,
        ...components,
      }}
      {...props}
    />
  );
}

function CalendarDayButton({
  className,
  day,
  modifiers,
  ...props
}: React.ComponentProps<typeof DayButton>) {
  const ref = React.useRef<HTMLButtonElement>(null);
  React.useEffect(() => {
    if (modifiers.focused) ref.current?.focus();
  }, [modifiers.focused]);

  return (
    <Button
      ref={ref}
      variant="ghost"
      data-day={day.isoDate}
      // The picked days: a range's two ends, or its first day before the second is picked.
      data-edge={(modifiers.selected && !modifiers.range_middle) || undefined}
      className={cn(
        'size-full rounded-md p-0 font-normal max-sm:h-full',
        modifiers.today && 'font-semibold text-primary',
        'data-edge:bg-primary-solid data-edge:text-primary-foreground data-edge:hover:bg-primary-solid dark:data-edge:hover:bg-primary-solid',
        className
      )}
      {...props}
    />
  );
}

export { Calendar };
