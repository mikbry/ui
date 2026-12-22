//! Localized calendar projections over validated civil dates.
use super::CalendarDate;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum CalendarLocale {
    #[default]
    English,
    Arabic,
    Hebrew,
    Persian,
}

const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const MONTHS_AR: [&str; 12] = [
    "يناير",
    "فبراير",
    "مارس",
    "أبريل",
    "مايو",
    "يونيو",
    "يوليو",
    "أغسطس",
    "سبتمبر",
    "أكتوبر",
    "نوفمبر",
    "ديسمبر",
];
const MONTHS_HE: [&str; 12] = [
    "ינואר",
    "פברואר",
    "מרץ",
    "אפריל",
    "מאי",
    "יוני",
    "יולי",
    "אוגוסט",
    "ספטמבר",
    "אוקטובר",
    "נובמבר",
    "דצמבר",
];
const MONTHS_FA: [&str; 12] = [
    "فروردین",
    "اردیبهشت",
    "خرداد",
    "تیر",
    "مرداد",
    "شهریور",
    "مهر",
    "آبان",
    "آذر",
    "دی",
    "بهمن",
    "اسفند",
];
const PERSIAN_DAY_OFFSETS: [i32; 12] = [0, 31, 62, 93, 124, 155, 186, 216, 246, 276, 306, 336];
// Julian day offsets used by date-fns-jalali's MIT-licensed calendar conversion.
const PERSIAN_EPOCH: i32 = 1_948_320;
const GREGORIAN_EPOCH: i32 = 1_721_426;

impl CalendarLocale {
    pub fn from_code(code: &str) -> Self {
        match code {
            "ar" => Self::Arabic,
            "he" => Self::Hebrew,
            "fa" => Self::Persian,
            _ => Self::English,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Arabic => "ar",
            Self::Hebrew => "he",
            Self::Persian => "fa",
        }
    }

    pub fn direction(self) -> mikui_runtime::Direction {
        match self {
            Self::English => mikui_runtime::Direction::Ltr,
            _ => mikui_runtime::Direction::Rtl,
        }
    }

    pub fn number(self, value: impl ToString) -> String {
        let text = value.to_string();
        if self != Self::Persian {
            return text;
        }
        text.chars()
            .map(|ch| {
                ch.to_digit(10)
                    .and_then(|digit| char::from_u32('۰' as u32 + digit))
                    .unwrap_or(ch)
            })
            .collect()
    }

    pub fn month_name(self, month: u8, abbreviated: bool) -> String {
        let months = match self {
            Self::English => MONTHS_EN,
            Self::Arabic => MONTHS_AR,
            Self::Hebrew => MONTHS_HE,
            Self::Persian => MONTHS_FA,
        };
        let Some(name) = month
            .checked_sub(1)
            .and_then(|index| months.get(usize::from(index)))
        else {
            return String::new();
        };
        if abbreviated && matches!(self, Self::English) {
            return name.chars().take(3).collect();
        }
        name.to_string()
    }

    /// First weekday using `CalendarDate::weekday` numbering.
    pub fn week_start(self) -> u8 {
        if self == Self::Persian {
            5
        } else {
            6
        }
    }

    pub fn weekdays(self) -> [&'static str; 7] {
        match self {
            Self::English => ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"],
            Self::Arabic => ["أحد", "اثنين", "ثلاثاء", "أربعاء", "خميس", "جمعة", "سبت"],
            Self::Hebrew => ["א׳", "ב׳", "ג׳", "ד׳", "ה׳", "ו׳", "ש׳"],
            Self::Persian => ["ش", "۱ش", "۲ش", "۳ش", "۴ش", "۵ش", "ج"],
        }
    }

    pub fn parts(self, date: CalendarDate) -> (i32, u8, u8) {
        if self != Self::Persian {
            return (i32::from(date.year()), date.month(), date.day());
        }
        let since_epoch = date.ordinal() + GREGORIAN_EPOCH - PERSIAN_EPOCH;
        let mut year = 1 + (33 * since_epoch + 3).div_euclid(12053);
        let mut day_of_year = since_epoch - persian_year_offset(year);
        if day_of_year < 0 {
            year -= 1;
            day_of_year = since_epoch - persian_year_offset(year);
        }
        let month = PERSIAN_DAY_OFFSETS
            .partition_point(|&offset| offset <= day_of_year)
            .saturating_sub(1);
        (
            year,
            month as u8 + 1,
            (day_of_year - PERSIAN_DAY_OFFSETS[month]) as u8 + 1,
        )
    }

    pub fn month_start(self, year: i32, month: u8) -> Option<CalendarDate> {
        if self != Self::Persian {
            return CalendarDate::new(year.try_into().ok()?, month, 1);
        }
        let days = *PERSIAN_DAY_OFFSETS.get(usize::from(month.checked_sub(1)?))?;
        if !(-622..=9380).contains(&year) {
            return None;
        }
        let ordinal = PERSIAN_EPOCH - GREGORIAN_EPOCH + persian_year_offset(year) + days;
        CalendarDate::MIN.checked_add_days(ordinal)
    }

    pub fn offset_month(self, date: CalendarDate, offset: i32) -> Option<CalendarDate> {
        let (year, month, _) = self.parts(date);
        let month = (year * 12 + i32::from(month) - 1).checked_add(offset)?;
        self.month_start(month.div_euclid(12), month.rem_euclid(12) as u8 + 1)
    }

    /// Visible month days including any leading and trailing days in the week.
    pub fn grid(self, date: CalendarDate, fixed_weeks: bool) -> [Option<CalendarDate>; 42] {
        let Some(first) = self.offset_month(date, 0) else {
            return [None; 42];
        };
        let lead = (first.weekday() + 7 - self.week_start()) % 7;
        let month_days = self
            .offset_month(date, 1)
            .map(|next| next.ordinal() - first.ordinal())
            .unwrap_or(i32::from(first.days_in_month()));
        let count = if fixed_weeks {
            42
        } else {
            7 * ((i32::from(lead) + month_days + 6) / 7)
        };
        std::array::from_fn(|index| {
            if index < count as usize {
                first.checked_add_days(index as i32 - i32::from(lead))
            } else {
                None
            }
        })
    }

    pub fn week_number(self, date: CalendarDate) -> u8 {
        let year = i32::from(date.year());
        let first = |year: i32| {
            let start = CalendarDate::new(year as u16, 1, 1)?;
            start.checked_add_days(-i32::from((start.weekday() + 7 - self.week_start()) % 7))
        };
        let origin = if first(year + 1).is_some_and(|next| next <= date) {
            first(year + 1)
        } else {
            first(year)
        }
        .unwrap_or(CalendarDate::MIN);
        ((date.ordinal() - origin.ordinal()) / 7 + 1) as u8
    }
}

fn persian_year_offset(year: i32) -> i32 {
    365 * (year - 1) + (8 * year + 21).div_euclid(33)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persian_calendar_uses_the_local_month_instead_of_renaming_a_gregorian_grid() {
        let june = CalendarDate::new(2025, 6, 12).unwrap();
        let farsi = CalendarLocale::Persian;
        assert_eq!(farsi.parts(june), (1404, 3, 22));
        assert_eq!(farsi.offset_month(june, 0), CalendarDate::new(2025, 5, 22));
        assert_eq!(farsi.offset_month(june, 1), CalendarDate::new(2025, 6, 22));
        assert_eq!(farsi.grid(june, false)[0], CalendarDate::new(2025, 5, 17));
    }
}
