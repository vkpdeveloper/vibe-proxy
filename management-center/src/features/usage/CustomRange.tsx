import { useState } from 'react';
import type { DateRange } from 'react-day-picker';
import { HugeiconsIcon } from '@hugeicons/react';
import { Calendar03Icon } from '@hugeicons/core-free-icons';
import { usePhone } from '@/components/layout/pageBar';
import { Button } from '@/components/ui/button';
import { Calendar } from '@/components/ui/calendar';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { cn } from '@/lib/utils';
import { formatSpan, shortcuts, type UsageRange } from './dateRange';

/** The calendar works in local dates, so a UTC day becomes the local date with the same numbers. */
function toLocal(date: string): Date {
  const [year, month, day] = date.split('-').map(Number);
  return new Date(year, month - 1, day);
}

function fromLocal(date: Date): string {
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${date.getFullYear()}-${month}-${day}`;
}

/** The "Custom" button beside the range presets, which opens a calendar to pick a span of days. */
export function CustomRange({
  range,
  today,
  language,
  onPick,
}: {
  range: UsageRange;
  today: string;
  language: string;
  onPick: (from: string, to: string) => void;
}) {
  const phone = usePhone();
  const [open, setOpen] = useState(false);
  const [draft, setDraft] = useState<DateRange>();
  const active = range.preset === 'custom';
  const todayDate = toLocal(today);

  const changeOpen = (next: boolean) => {
    // Start from the dates on screen, so a preset can be nudged instead of picked from scratch.
    if (next) {
      setDraft(
        range.from && range.to ? { from: toLocal(range.from), to: toLocal(range.to) } : undefined
      );
    }
    setOpen(next);
  };
  const apply = (from: string, to: string) => {
    onPick(from, to);
    setOpen(false);
  };

  const from = draft?.from && fromLocal(draft.from);
  // One picked day is a one-day range.
  const to = draft?.to ? fromLocal(draft.to) : from;
  // Two months show side by side on desktop, with the end of the range in the right one.
  const lastMonth = draft?.to ?? todayDate;
  const defaultMonth = new Date(lastMonth.getFullYear(), lastMonth.getMonth() - (phone ? 0 : 1));

  return (
    <Popover open={open} onOpenChange={changeOpen}>
      <PopoverTrigger asChild>
        <Button
          variant="outline"
          size="lg"
          className={cn(
            'px-3 max-sm:flex-1 max-sm:basis-[calc(50%-4px)]',
            active
              ? 'border-foreground/25 bg-foreground/15 hover:bg-foreground/15 dark:bg-foreground/15 dark:hover:bg-foreground/15'
              : 'text-muted-foreground'
          )}
        >
          <HugeiconsIcon icon={Calendar03Icon} data-icon="inline-start" strokeWidth={1.75} />
          {active && range.from && range.to
            ? formatSpan(range.from, range.to, today, language)
            : 'Custom'}
        </Button>
      </PopoverTrigger>
      <PopoverContent
        align="start"
        collisionPadding={16}
        aria-label="Custom dates"
        className="max-h-(--radix-popover-content-available-height) w-auto max-w-(--radix-popover-content-available-width) gap-3 overflow-y-auto p-3"
      >
        <div className="flex flex-wrap gap-1.5">
          {shortcuts(today).map((shortcut) => (
            <Button
              key={shortcut.label}
              variant="secondary"
              className="max-sm:flex-1"
              onClick={() => apply(shortcut.from, shortcut.to)}
            >
              {shortcut.label}
            </Button>
          ))}
        </div>
        <Calendar
          mode="range"
          resetOnSelect
          selected={draft}
          onSelect={setDraft}
          numberOfMonths={phone ? 1 : 2}
          defaultMonth={defaultMonth}
          today={todayDate}
          endMonth={todayDate}
          disabled={{ after: todayDate }}
          formatters={{
            formatCaption: (month) =>
              month.toLocaleDateString(language, { month: 'long', year: 'numeric' }),
            formatWeekdayName: (day) => day.toLocaleDateString(language, { weekday: 'short' }),
          }}
        />
        <div className="flex items-center justify-between gap-3">
          <span className="text-[13px] text-muted-foreground" aria-live="polite">
            {from && to ? formatSpan(from, to, today, language) : 'Pick a start and end day'}
          </span>
          <Button
            size="lg"
            className="px-4"
            disabled={!from || !to}
            onClick={() => from && to && apply(from, to)}
          >
            Apply
          </Button>
        </div>
      </PopoverContent>
    </Popover>
  );
}
