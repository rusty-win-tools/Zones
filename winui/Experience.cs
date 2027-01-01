using System.Globalization;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;

namespace RustyPreview;

public sealed partial class ShiftStyles : ResourceDictionary
{
    public ShiftStyles() => InitializeComponent();
}

public sealed partial class MainWindow
{
    private readonly ShiftStyles shiftStyles = new();
    private static string TextOf(JsonElement owner, string key) => owner.GetProperty(key).GetString() ?? "";
    private static string ClockOf(int minutes) => $"{minutes / 60:00}:{minutes % 60:00}";
    private static DateTimeOffset DayOf(string date) =>
        new(DateTime.ParseExact(date, "yyyy-MM-dd", CultureInfo.InvariantCulture).AddHours(12));

    private static StackPanel Group(params UIElement[] children)
    {
        var group = new StackPanel { Spacing = 10 };
        foreach (var child in children) group.Children.Add(child);
        return group;
    }

    private static TextBlock Detail(string text)
    {
        var detail = Caption(text);
        detail.TextWrapping = TextWrapping.Wrap;
        detail.TextTrimming = TextTrimming.None;
        return detail;
    }

    private static TextBlock LocalTime(string text)
    {
        var time = RustyUi.Cell(text, numeric: true);
        time.TextWrapping = TextWrapping.Wrap;
        time.TextTrimming = TextTrimming.None;
        return time;
    }

    private static TextBlock Note(string text) => new() { Text = text, TextWrapping = TextWrapping.Wrap };
    private static InfoBar Warning(string text) => new()
    {
        Message = text, IsOpen = true, Severity = InfoBarSeverity.Warning, IsClosable = false
    };

    private static NumberBox CountField(string label, int min, int max) => new()
    {
        Header = label, Minimum = min, Maximum = max, Value = min, MinWidth = 0,
        SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact
    };

    private static int Whole(NumberBox field)
    {
        if (!double.IsFinite(field.Value) || Math.Truncate(field.Value) != field.Value)
            throw new InvalidOperationException($"Enter a whole number for {field.Header}.");
        return (int)field.Value;
    }

    private Grid ShiftBar(JsonElement slot, int duration, string hours)
    {
        var bar = new Grid { Style = (Style)shiftStyles["Timeline"] };
        void Shade(int begin, int end, double opacity)
        {
            var band = new Grid();
            foreach (var width in new[] { begin, end - begin, 1440 - end })
                band.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(width, GridUnitType.Star) });
            var fill = new Border { Style = (Style)shiftStyles["Band"], Opacity = opacity };
            Grid.SetColumn(fill, 1);
            band.Children.Add(fill);
            bar.Children.Add(band);
        }
        foreach (var run in slot.GetProperty("shifts").EnumerateArray())
            Shade(run[0].GetInt32(), run[1].GetInt32(), 0.33);
        Shade(360, 360 + duration, 1);
        var clocks = slot.GetProperty("clocks").EnumerateArray().Select(mark => (
            From: mark[0].GetInt32(),
            Local: DateTime.ParseExact(mark[1].GetString() ?? "", "yyyy-MM-dd HH:mm", CultureInfo.InvariantCulture),
            Offset: mark[2].GetString())).ToArray();
        string ClockAt(int minute)
        {
            var segment = clocks.Last(mark => mark.From <= minute);
            return $"{segment.Local.AddMinutes(minute - segment.From):ddd, MMM d · HH:mm} UTC{segment.Offset}";
        }
        var tip = new ToolTip { Content = hours };
        AutomationProperties.SetName(bar, $"Shift timeline from {ClockAt(0)}. Working hours: {hours}. Meeting: {TextOf(slot, "span")}.");
        ToolTipService.SetToolTip(bar, tip);
        bar.PointerMoved += (_, args) =>
        {
            if (bar.ActualWidth <= 0) return;
            int minute = Math.Clamp((int)(1440 * args.GetCurrentPoint(bar).Position.X / bar.ActualWidth), 0, 1439);
            tip.Content = $"{ClockAt(minute)}\n{hours}";
        };
        return bar;
    }

    private void BuildPages()
    {
        var title = new TextBox { Header = "Meeting title", PlaceholderText = "Optional", MaxLength = 100 };
        var source = new ComboBox { Header = "Source city", MinWidth = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
        var day = new CalendarDatePicker { Header = "Date", MinDate = DayOf("1970-01-01"),
            MaxDate = DayOf("2099-12-31"), MinWidth = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
        var start = new TimePicker { Header = "Start", ClockIdentifier = "24HourClock", MinWidth = 0,
            HorizontalAlignment = HorizontalAlignment.Stretch };
        var duration = CountField("Elapsed minutes", 1, 720);
        var pattern = new ComboBox { Header = "Repeat", MinWidth = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
        var count = CountField("Meetings", 2, 52);
        var fold = new ComboBox { Header = "Repeated hour", ItemsSource = new[] { "Ask", "Earlier", "Later" },
            MinWidth = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
        var inspect = new ComboBox { Header = "Occurrence in source city", MinWidth = 0, HorizontalAlignment = HorizontalAlignment.Stretch };
        var nextAlert = new Button { Content = "Next clock alert", Visibility = Visibility.Collapsed };
        var status = Detail("Loading the saved meeting…");
        var suggestions = new Border { Visibility = Visibility.Collapsed };
        var slots = Group();
        var cityRows = new Border();
        var database = Detail("");
        var cityCount = Heading("");
        var share = new TextBlock { IsTextSelectionEnabled = true, TextWrapping = TextWrapping.Wrap };
        var shareNotice = new Border();
        var exportName = new TextBox { Header = "New text file", Text = "meeting-local-times.txt", MaxLength = 180 };
        var loading = new ProgressBar { IsIndeterminate = true, Visibility = Visibility.Collapsed };
        var planner = new ScrollViewer();
        var cityPage = new ScrollViewer();
        var sharePage = new ScrollViewer();
        JsonElement state = default;
        string[] zones = [];
        bool busy = false, rendering = false, dirty = false;
        CanClosePreviewAsync = async () => !busy && (!dirty || await ConfirmAsync("Discard meeting edits?",
            "The changes you haven't compared yet will be lost.", "Discard"));

        void MarkChanged()
        {
            if (rendering || dirty || state.ValueKind == JsonValueKind.Undefined) return;
            dirty = true;
            status.Text = "Opening Cities or Share also saves your changes.";
            suggestions.Visibility = Visibility.Collapsed;
            slots.Children.Clear();
            slots.Children.Add(RustyUi.Empty("\uE823", "Meeting changed",
                "Compare & save to update local times, or find an overlap across all shifts."));
            inspect.Visibility = Visibility.Collapsed;
            nextAlert.Visibility = Visibility.Collapsed;
        }
        title.TextChanging += (_, _) => MarkChanged();
        source.SelectionChanged += (_, _) =>
        {
            ToolTipService.SetToolTip(source, source.SelectedItem);
            MarkChanged();
        };
        day.DateChanged += (_, _) => MarkChanged();
        start.TimeChanged += (_, _) => MarkChanged();
        duration.ValueChanged += (_, _) => MarkChanged();
        pattern.SelectionChanged += (_, _) => { count.IsEnabled = pattern.SelectedIndex > 0; MarkChanged(); };
        count.ValueChanged += (_, _) => MarkChanged();
        fold.SelectionChanged += (_, _) => MarkChanged();

        object Meeting(int? sourceIndex = null) => new
        {
            source = sourceIndex ?? source.SelectedIndex, title = title.Text,
            date = day.Date?.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture)
                ?? throw new InvalidOperationException("Choose the meeting date."),
            time = start.Time.ToString(@"hh\:mm", CultureInfo.InvariantCulture),
            duration = Whole(duration), repeat = (string)pattern.SelectedItem,
            count = Whole(count), fold = (string)fold.SelectedItem
        };

        void ShowOccurrence()
        {
            if (rendering || dirty || inspect.SelectedIndex < 0) return;
            ToolTipService.SetToolTip(inspect, inspect.SelectedItem);
            var meeting = state.GetProperty("meeting");
            var cities = meeting.GetProperty("cities");
            var item = state.GetProperty("events")[inspect.SelectedIndex];
            slots.Children.Clear();
            if (item.GetProperty("issue").ValueKind == JsonValueKind.String)
            {
                slots.Children.Add(Warning($"Not scheduled · {TextOf(item, "issue")}"));
                return;
            }
            slots.Children.Add(RustyUi.Cells((Detail("Start in UTC"), .65), (LocalTime(TextOf(item, "utc")), 1.35)));
            slots.Children.Add(Detail("24 hours from 6 hours before the start. Light bands show shifts in 15-minute steps; solid bands show the meeting. Hover for local time."));
            int i = 0;
            foreach (var slot in item.GetProperty("slots").EnumerateArray())
            {
                var city = cities[i];
                string hours = state.GetProperty("hours")[i].GetString() ?? "";
                var label = slot.GetProperty("working").GetBoolean() ? "Within hours" : "Outside hours";
                var name = Label(TextOf(city, "name"));
                name.TextWrapping = TextWrapping.Wrap;
                var info = Group(Row(new Grid(), name, RustyUi.Badge(label)),
                    LocalTime(TextOf(slot, "span")), ShiftBar(slot, meeting.GetProperty("duration").GetInt32(), hours),
                    Detail($"{TextOf(city, "zone")}   ·   {hours}"));
                info.Spacing = 6;
                foreach (var flag in slot.GetProperty("flags").EnumerateArray())
                    info.Children.Add(Warning(flag.GetString() ?? ""));
                slots.Children.Add(RustyUi.Inset(info));
                i++;
            }
            if (i == 1)
                slots.Children.Add(Group(Detail("Add another city to compare working hours."),
                    ActionButton("Add city", () => EditCity(null, default))));
        }
        inspect.SelectionChanged += (_, _) => ShowOccurrence();
        nextAlert.Click += (_, _) =>
        {
            var events = state.GetProperty("events");
            int count = events.GetArrayLength();
            for (int step = 1; step <= count; step++)
            {
                int index = (inspect.SelectedIndex + step) % count;
                if (!events[index].GetProperty("alert").GetBoolean()) continue;
                inspect.SelectedIndex = index;
                break;
            }
        };

        void Render(JsonElement data)
        {
            state = data;
            rendering = true;
            try
            {
                if (data.TryGetProperty("zones", out var list))
                {
                    zones = list.Deserialize<string[]>() ?? [];
                    pattern.ItemsSource = data.GetProperty("patterns").Deserialize<string[]>();
                    database.Text = $"Offline IANA {TextOf(data, "database")} · Overnight shifts belong to the day they begin.";
                }
                var meeting = data.GetProperty("meeting");
                var cities = meeting.GetProperty("cities").EnumerateArray().ToArray();
                source.ItemsSource = cities.Select(city => $"{TextOf(city, "name")}  ·  {TextOf(city, "zone")}").ToArray();
                source.SelectedIndex = 0;
                title.Text = TextOf(meeting, "title");
                day.Date = DayOf(TextOf(meeting, "date"));
                start.Time = TimeSpan.ParseExact(TextOf(meeting, "time"), @"hh\:mm", CultureInfo.InvariantCulture);
                duration.Value = meeting.GetProperty("duration").GetInt32();
                pattern.SelectedItem = TextOf(meeting, "repeat");
                count.Value = meeting.GetProperty("count").GetInt32();
                count.IsEnabled = pattern.SelectedIndex > 0;
                fold.SelectedItem = TextOf(meeting, "fold");
                var events = data.GetProperty("events").EnumerateArray().ToArray();
                int alerts = events.Count(e => e.GetProperty("alert").GetBoolean());
                inspect.ItemsSource = events.Select((e, i) => $"#{i + 1}   {TextOf(e, "requested")}   ·   {TextOf(e, "summary")}").ToArray();
                inspect.SelectedIndex = 0;
                inspect.Visibility = Visibility.Visible;
                nextAlert.Visibility = ShowIf(alerts > 0 && events.Length > 1);
                status.Text = $"{cities.Length} {(cities.Length == 1 ? "city" : "cities")}  ·  " +
                    $"{events.Length} {(events.Length == 1 ? "occurrence" : "occurrences")}  ·  " +
                    $"{alerts} clock {(alerts == 1 ? "alert" : "alerts")}";
                share.Text = TextOf(data, "share");
                shareNotice.Child = events.Any(e => e.GetProperty("issue").ValueKind == JsonValueKind.String)
                    ? Warning("Unresolved occurrences say NOT SCHEDULED. Check them in Plan before sharing.")
                    : Detail("Review the full series before sharing. No invitations are sent.");
                cityCount.Text = $"Working hours  ·  {cities.Length} of 16";
                var cards = new List<FrameworkElement>();
                for (int i = 0; i < cities.Length; i++)
                {
                    int index = i;
                    var city = cities[i];
                    string name = TextOf(city, "name");
                    var buttons = new List<Button> { ActionButton("Edit hours & zone", () => EditCity(index, city)) };
                    if (index > 0)
                        buttons.Add(ActionButton("Use as source", () => Run(new { op = "compare", meeting = Meeting(index) })));
                    if (cities.Length > 1)
                    {
                        buttons.Add(ActionButton("Remove", async () =>
                        {
                            if (await ConfirmAsync("Remove city?", $"Remove {name} and its working hours from this comparison?", "Remove"))
                                await Run(new { op = "remove", index });
                        }));
                    }
                    foreach (var button in buttons) AutomationProperties.SetName(button, $"{button.Content}: {name}");
                    var cityName = Heading(name);
                    cityName.TextWrapping = TextWrapping.Wrap;
                    var zone = Detail(TextOf(city, "zone"));
                    var heading = i == 0 ? Row(new Grid(), cityName, RustyUi.Badge("Source")) : (FrameworkElement)cityName;
                    cards.Add(Card(Group(heading, zone, LocalTime(data.GetProperty("hours")[i].GetString() ?? ""),
                        RustyUi.Toolbar(buttons.ToArray()))));
                }
                cityRows.Child = RustyUi.Tiles(cards, 404, 3);
                suggestions.Visibility = Visibility.Collapsed;
                if (data.TryGetProperty("suggestions", out var choices))
                {
                    var matches = choices.EnumerateArray().ToArray();
                    if (matches.Length == 0)
                        suggestions.Child = Warning("No shared slot in seven days. Try a shorter meeting or wider shifts.");
                    else
                    {
                        var heading = Heading($"First common starts in {TextOf(cities[0], "name")}");
                        heading.TextWrapping = TextWrapping.Wrap;
                        var choicesPanel = RustyUi.Toolbar(matches.Select(option =>
                            ActionButton(TextOf(option, "label"), async () =>
                            {
                                day.Date = DayOf(TextOf(option, "date"));
                                start.Time = TimeSpan.ParseExact(TextOf(option, "time"), @"hh\:mm", CultureInfo.InvariantCulture);
                                await Compare();
                            })).ToArray());
                        suggestions.Child = Group(heading,
                            Detail("Next seven days · 15-minute steps · every occurrence fits. Choose a start to apply it."), choicesPanel);
                    }
                    suggestions.Visibility = Visibility.Visible;
                }
                dirty = false;
            }
            finally { rendering = false; }
            ShowOccurrence();
        }

        async Task Run(object request)
        {
            if (busy) return;
            busy = true;
            planner.IsEnabled = cityPage.IsEnabled = sharePage.IsEnabled = false;
            loading.Visibility = Visibility.Visible;
            try { Render(await CallAsync(request)); }
            finally
            {
                loading.Visibility = Visibility.Collapsed;
                planner.IsEnabled = true;
                cityPage.IsEnabled = sharePage.IsEnabled = !dirty && state.ValueKind != JsonValueKind.Undefined;
                busy = false;
            }
        }

        async Task Compare(bool overlap = false)
        {
            if (state.ValueKind == JsonValueKind.Undefined) { await Run(new { op = "load" }); return; }
            if (overlap && source.Items.Count == 1)
            {
                if (dirty) await Run(new { op = "compare", meeting = Meeting() });
                await EditCity(null, default);
                return;
            }
            await Run(new { op = overlap ? "overlap" : "compare", meeting = Meeting() });
        }

        async Task ShowPlan()
        {
            if (state.ValueKind == JsonValueKind.Undefined) await Run(new { op = "load" });
        }

        async Task ShowSaved()
        {
            cityPage.IsEnabled = sharePage.IsEnabled = false;
            if (dirty) await Compare(); else await ShowPlan();
            cityPage.IsEnabled = sharePage.IsEnabled = !dirty && !busy && state.ValueKind != JsonValueKind.Undefined;
        }

        async Task EditCity(int? index, JsonElement city)
        {
            var zone = new AutoSuggestBox { Header = "IANA time zone", PlaceholderText = "Search New York, Tokyo, UTC…",
                Text = index.HasValue ? TextOf(city, "zone") : "" };
            zone.TextChanged += (sender, args) =>
            {
                if (args.Reason != AutoSuggestionBoxTextChangeReason.UserInput) return;
                string term = sender.Text.Trim().Replace(' ', '_');
                sender.ItemsSource = zones.Where(z => z.Contains(term, StringComparison.OrdinalIgnoreCase)).Take(40).ToArray();
            };
            var name = new TextBox { Header = "Display name", MaxLength = 48, PlaceholderText = "Defaults to zone city",
                Text = index.HasValue ? TextOf(city, "name") : "" };
            static string CityOf(string zoneName) => zoneName.Split('/')[^1].Replace('_', ' ');
            string suggested = CityOf(zone.Text);
            zone.SuggestionChosen += (sender, args) =>
            {
                sender.Text = (string)args.SelectedItem;
                var updated = CityOf(sender.Text);
                if (string.IsNullOrWhiteSpace(name.Text) || name.Text == suggested) name.Text = updated;
                suggested = updated;
            };
            var open = new TextBox { Header = "Opens · HH:MM", MaxLength = 5,
                Text = index.HasValue ? ClockOf(city.GetProperty("open").GetInt32()) : "09:00" };
            var close = new TextBox { Header = "Closes · HH:MM", MaxLength = 5,
                Text = index.HasValue ? ClockOf(city.GetProperty("close").GetInt32()) : "17:00" };
            var days = new[] { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }.Select((dayName, i) =>
                new ToggleButton { Content = dayName, MinWidth = 0, Padding = new Thickness(4, 6, 4, 6),
                    HorizontalAlignment = HorizontalAlignment.Stretch,
                    IsChecked = index.HasValue ? city.GetProperty("days")[i].GetBoolean() : i < 5 }).ToArray();
            var error = new InfoBar { IsClosable = false, Severity = InfoBarSeverity.Error };
            var dialog = new ContentDialog
            {
                Title = index.HasValue ? "Edit city" : "Add a city", XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme,
                Content = Group(zone, name, Note("Local shift start days"), RustyUi.Tiles(days, 40, 7),
                    RustyUi.Pair(open, close, 260),
                    Detail("Earlier closing times mean overnight. For a full day, enter 00:00 to 24:00."), error),
                PrimaryButtonText = "Save city", CloseButtonText = "Cancel"
            };
            var find = new KeyboardAccelerator { Key = VirtualKey.F, Modifiers = VirtualKeyModifiers.Control };
            find.Invoked += (_, args) => { args.Handled = true; zone.Focus(FocusState.Keyboard); };
            dialog.KeyboardAccelerators.Add(find);
            dialog.PrimaryButtonClick += async (_, args) =>
            {
                var pending = args.GetDeferral();
                try
                {
                    string selected = zones.FirstOrDefault(z => z.Equals(zone.Text.Trim().Replace(' ', '_'),
                        StringComparison.OrdinalIgnoreCase)) ?? throw new InvalidOperationException("Choose a listed time zone.");
                    await Run(new { op = "city", index, zone = selected, name = name.Text, open = open.Text,
                        close = close.Text, days = days.Select(toggle => toggle.IsChecked == true).ToArray() });
                }
                catch (Exception ex)
                {
                    args.Cancel = true;
                    error.Message = ex.Message;
                    error.IsOpen = true;
                }
                finally { pending.Complete(); }
            };
            if (hostDialog || hostClosing) return;
            hostDialog = true;
            try { await dialog.ShowAsync(); }
            finally { hostDialog = false; }
        }

        void StepDay(int amount)
        {
            if (day.Date is not DateTimeOffset current) return;
            var next = current.AddDays(amount);
            if (next.Year is >= 1970 and <= 2099) day.Date = DayOf(next.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture));
        }
        var previous = IconButton("\uE76B", "Previous day");
        var next = IconButton("\uE76C", "Next day");
        previous.Click += (_, _) => StepDay(-1);
        next.Click += (_, _) => StepDay(1);
        var today = ActionButton("Today", async () =>
        {
            int selected = source.SelectedIndex;
            var result = await CallAsync(new { op = "today", source = selected });
            if (source.SelectedIndex == selected) day.Date = DayOf(result.GetString() ?? "");
        });
        AutomationProperties.SetName(today, "Today in source city");
        ToolTipService.SetToolTip(today, "Today in source city");
        var stepper = RustyUi.Toolbar(previous, today, next);
        stepper.VerticalAlignment = VerticalAlignment.Bottom;
        var repeatedHelp = Detail("If clocks go back, choose which local time to use.");
        repeatedHelp.VerticalAlignment = VerticalAlignment.Bottom;
        var editor = Card(Group(Heading("Meeting details"), RustyUi.Pair(title, source, 500),
            Detail("Changing source keeps the same local time, not the instant."),
            RustyUi.Pair(day, stepper, 338, 1.06),
            RustyUi.Pair(start, duration, 306, 1.35),
            RustyUi.Pair(pattern, count, 258, 1.35),
            RustyUi.Pair(fold, repeatedHelp, 300, .86),
            RustyUi.Toolbar(ActionButton("Compare & save", () => Compare(), true), ActionButton("Find overlap", () => Compare(true))),
            suggestions));
        editor.VerticalAlignment = VerticalAlignment.Top;
        var comparison = Card(Group(RustyUi.Toolbar(Heading("Local times"), nextAlert), status, inspect, slots));
        comparison.VerticalAlignment = VerticalAlignment.Top;
        planner.Content = Group(loading, RustyUi.Pair(editor, comparison, 848, .86));
        cityPage.Content = Group(RustyUi.Toolbar(cityCount, ActionButton("Add city", () => EditCity(null, default), true),
            ActionButton("Back to plan", () => { GoTo(0); return Task.CompletedTask; })), database, cityRows);
        var copy = ActionButton("Copy local times", () =>
        {
            var package = new DataPackage();
            package.SetText(share.Text);
            if (!Clipboard.SetContentWithOptions(package, new ClipboardContentOptions { IsAllowedInHistory = false, IsRoamable = false }))
                throw new InvalidOperationException("The clipboard is busy. Try again.");
            Notify("Copied local times.", InfoBarSeverity.Success);
            return Task.CompletedTask;
        }, true);
        var save = ActionButton("Choose folder & save", async () =>
        {
            var name = exportName.Text.Trim();
            if (name.Length == 0 || name.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                throw new InvalidOperationException("Enter a filename without a path.");
            if (!name.EndsWith(".txt", StringComparison.OrdinalIgnoreCase)) name += ".txt";
            if (busy) return;
            busy = true;
            try
            {
                var folder = await OpenFolderAsync();
                if (folder is null) return;
                await CallAsync(new { op = "export", path = Path.Combine(folder, name) });
                Notify("Saved local times.", InfoBarSeverity.Success);
            }
            finally { busy = false; }
        });
        var delivery = Card(Group(Heading("Copy or save"), shareNotice, copy, exportName,
            Detail("Save as a new UTF-8 text file. Existing files are never replaced."), save));
        delivery.VerticalAlignment = VerticalAlignment.Top;
        sharePage.Content = RustyUi.Pair(delivery, Card(Group(Heading("Local times"), share)), 784, .55);
        AddPage("Plan", "\uE823", planner, ShowPlan,
            ActionButton("Cities & hours", () => { GoTo(1); return Task.CompletedTask; }));
        AddPage("Cities", "\uE774", cityPage, ShowSaved);
        AddPage("Share", "\uE72D", sharePage, ShowSaved);
        AddAccelerator(VirtualKey.N, VirtualKeyModifiers.Control, async () => await GuardAsync(async () =>
        {
            if (busy) return;
            await ShowSaved();
            GoTo(1);
            await EditCity(null, default);
        }));
        AddAccelerator(VirtualKey.R, VirtualKeyModifiers.Control, async () => await GuardAsync(async () =>
        {
            if (busy) return;
            await ShowPlan();
            GoTo(0);
            await Compare(true);
        }));
        AddAccelerator(VirtualKey.E, VirtualKeyModifiers.Control, () => GoTo(2));
    }
}
