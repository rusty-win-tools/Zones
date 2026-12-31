using System.Globalization;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;

namespace RustyPreview;

public sealed partial class MainWindow
{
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

    private static StackPanel Actions(params UIElement[] children)
    {
        var row = Group(children);
        row.Orientation = Orientation.Horizontal;
        return row;
    }

    private static Grid Columns(params FrameworkElement[] fields)
    {
        var grid = new Grid { ColumnSpacing = 10 };
        foreach (var field in fields)
        {
            Grid.SetColumn(field, grid.ColumnDefinitions.Count);
            grid.ColumnDefinitions.Add(new ColumnDefinition());
            grid.Children.Add(field);
        }
        return grid;
    }

    private static TextBlock Note(string text) => new() { Text = text, TextWrapping = TextWrapping.Wrap };
    private static InfoBar Warning(string text) => new()
    {
        Message = text, IsOpen = true, Severity = InfoBarSeverity.Warning, IsClosable = false
    };

    private static NumberBox CountField(string label, int min, int max) => new()
    {
        Header = label, Minimum = min, Maximum = max, Value = min,
        SpinButtonPlacementMode = NumberBoxSpinButtonPlacementMode.Compact
    };

    private static int Whole(NumberBox field)
    {
        if (!double.IsFinite(field.Value) || Math.Truncate(field.Value) != field.Value)
            throw new InvalidOperationException($"Enter a whole number for {field.Header}.");
        return (int)field.Value;
    }

    private static Grid ShiftBar(JsonElement slot, int duration, string hours)
    {
        var bar = new Grid { Height = 12, CornerRadius = new CornerRadius(3),
            Background = (Brush)Application.Current.Resources["PreviewTint"] };
        void Shade(int begin, int end, double opacity)
        {
            var band = new Grid();
            foreach (var width in new[] { begin, end - begin, 1440 - end })
                band.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(width, GridUnitType.Star) });
            var fill = new Border { Background = (Brush)Application.Current.Resources["PreviewAccent"],
                Opacity = opacity, MinWidth = 2, CornerRadius = new CornerRadius(2) };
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
        var tip = new ToolTip { Content = hours };
        ToolTipService.SetToolTip(bar, tip);
        bar.PointerMoved += (_, args) =>
        {
            if (bar.ActualWidth <= 0) return;
            int minute = Math.Clamp((int)(1440 * args.GetCurrentPoint(bar).Position.X / bar.ActualWidth), 0, 1439);
            var segment = clocks.Last(mark => mark.From <= minute);
            tip.Content = $"{segment.Local.AddMinutes(minute - segment.From):ddd, MMM d · HH:mm} UTC{segment.Offset}\n{hours}";
        };
        return bar;
    }

    private void BuildPages()
    {
        var title = new TextBox { Header = "Meeting title", PlaceholderText = "Optional", MaxLength = 100 };
        var source = new ComboBox { Header = "Source city", HorizontalAlignment = HorizontalAlignment.Stretch };
        var day = new CalendarDatePicker { Header = "Date", MinDate = DayOf("1970-01-01"),
            MaxDate = DayOf("2099-12-31"), HorizontalAlignment = HorizontalAlignment.Stretch };
        var start = new TimePicker { Header = "Start", ClockIdentifier = "24HourClock",
            HorizontalAlignment = HorizontalAlignment.Stretch };
        var duration = CountField("Elapsed minutes", 1, 720);
        var pattern = new ComboBox { Header = "Repeat", HorizontalAlignment = HorizontalAlignment.Stretch };
        var count = CountField("Meetings", 2, 52);
        var fold = new ComboBox { Header = "Repeated hour", ItemsSource = new[] { "Ask", "Earlier", "Later" },
            HorizontalAlignment = HorizontalAlignment.Stretch };
        var inspect = new ComboBox { Header = "Occurrence · source time", HorizontalAlignment = HorizontalAlignment.Stretch };
        var nextAlert = new Button { Content = "Next clock alert", Visibility = Visibility.Collapsed };
        var status = Note("Loading the saved meeting…");
        var suggestions = Group();
        var slots = Group();
        var cityRows = Group();
        var database = Note("");
        var share = new TextBlock { IsTextSelectionEnabled = true, TextWrapping = TextWrapping.Wrap };
        var shareNotice = Note("");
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
            if (rendering || state.ValueKind == JsonValueKind.Undefined) return;
            dirty = true;
            status.Text = "Compare to update local times. Changes also apply when opening Cities or Share.";
            suggestions.Children.Clear();
            slots.Children.Clear();
            inspect.Visibility = Visibility.Collapsed;
            nextAlert.Visibility = Visibility.Collapsed;
        }
        title.TextChanging += (_, _) => MarkChanged();
        source.SelectionChanged += (_, _) => MarkChanged();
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
            var meeting = state.GetProperty("meeting");
            var cities = meeting.GetProperty("cities");
            var item = state.GetProperty("events")[inspect.SelectedIndex];
            slots.Children.Clear();
            if (item.GetProperty("issue").ValueKind == JsonValueKind.String)
            {
                slots.Children.Add(Warning($"Not scheduled · {TextOf(item, "issue")}"));
                return;
            }
            slots.Children.Add(Heading(TextOf(item, "utc")));
            slots.Children.Add(Note("24 elapsed hours, starting 6 hours before the meeting. Hover for local time. Light shading shows shifts in 15-minute steps; solid shading shows the meeting."));
            int i = 0;
            foreach (var slot in item.GetProperty("slots").EnumerateArray())
            {
                var city = cities[i];
                string hours = state.GetProperty("hours")[i].GetString() ?? "";
                var label = slot.GetProperty("working").GetBoolean() ? "Within hours" : "Outside hours";
                var info = Group(Heading($"{TextOf(city, "name")}  ·  {label}"),
                    Note(TextOf(slot, "span")), ShiftBar(slot, meeting.GetProperty("duration").GetInt32(), hours),
                    Caption($"{TextOf(city, "zone")}   ·   {hours}"));
                foreach (var flag in slot.GetProperty("flags").EnumerateArray())
                    info.Children.Add(Warning(flag.GetString() ?? ""));
                slots.Children.Add(Card(info));
                i++;
            }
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
                    database.Text = $"Offline IANA {TextOf(data, "database")} · up to 16 cities. Overnight shifts belong to the day they begin.";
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
                status.Text = cities.Length == 1 ? "Add another city in Cities to compare work hours."
                    : $"{cities.Length} cities  ·  {events.Length} occurrence(s)  ·  {alerts} clock alert(s)";
                share.Text = TextOf(data, "share");
                shareNotice.Text = events.Any(e => e.GetProperty("issue").ValueKind == JsonValueKind.String)
                    ? "Unresolved occurrences say NOT SCHEDULED. Check them in Plan before sharing."
                    : "Review all local times. Nothing is sent and existing files are never replaced.";
                cityRows.Children.Clear();
                for (int i = 0; i < cities.Length; i++)
                {
                    int index = i;
                    var city = cities[i];
                    string name = TextOf(city, "name");
                    var buttons = Actions(ActionButton("Edit hours & zone", () => EditCity(index, city)));
                    if (index > 0)
                        buttons.Children.Add(ActionButton("Use as source", () => Run(new { op = "compare", meeting = Meeting(index) })));
                    if (cities.Length > 1)
                    {
                        buttons.Children.Add(ActionButton("Remove", async () =>
                        {
                            if (await ConfirmAsync("Remove city?", $"Remove {name} and its working hours from this comparison?", "Remove"))
                                await Run(new { op = "remove", index });
                        }));
                    }
                    cityRows.Children.Add(Card(Group(Heading(i == 0 ? $"{name}  ·  Source" : name),
                        Note($"{TextOf(city, "zone")}   ·   {data.GetProperty("hours")[i].GetString()}"), buttons)));
                }
                suggestions.Children.Clear();
                if (data.TryGetProperty("suggestions", out var choices))
                {
                    var matches = choices.EnumerateArray().ToArray();
                    if (matches.Length == 0)
                        suggestions.Children.Add(Warning("No shared slot in seven days. Try a shorter meeting or wider shifts."));
                    else
                    {
                        suggestions.Children.Add(Heading($"First common starts in {TextOf(cities[0], "name")}"));
                        suggestions.Children.Add(Note("Next seven days · 15-minute grid · every occurrence must fit. Choose a start to apply it."));
                        foreach (var option in matches)
                        {
                            suggestions.Children.Add(ActionButton(TextOf(option, "label"), async () =>
                            {
                                day.Date = DayOf(TextOf(option, "date"));
                                start.Time = TimeSpan.ParseExact(TextOf(option, "time"), @"hh\:mm", CultureInfo.InvariantCulture);
                                await Compare();
                            }));
                        }
                    }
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
                Title = index.HasValue ? "Edit city" : "Add a city", XamlRoot = Root.XamlRoot,
                Content = Group(zone, name, Note("Local shift start days"), Columns(days), Columns(open, close),
                    Note("Earlier closing times mean overnight. For a full day, enter 00:00 to 24:00."), error),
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
        var today = ActionButton("Today in source city", async () =>
        {
            int selected = source.SelectedIndex;
            var result = await CallAsync(new { op = "today", source = selected });
            if (source.SelectedIndex == selected) day.Date = DayOf(result.GetString() ?? "");
        });
        planner.Content = Group(loading, Card(Group(Columns(title, source), Columns(day, start, duration),
            Actions(previous, today, next),
            Columns(pattern, count, fold), Note("Changing source keeps the same wall time, not the instant."),
            Actions(ActionButton("Compare & save", () => Compare(), true), ActionButton("Find overlap", () => Compare(true)), nextAlert),
            status)), suggestions, inspect, slots);
        cityPage.Content = Group(database, Actions(ActionButton("Add city", () => EditCity(null, default), true),
            ActionButton("Back to plan", () => { GoTo(0); return Task.CompletedTask; })), cityRows);
        sharePage.Content = Group(shareNotice, exportName, Actions(ActionButton("Copy local times", () =>
        {
            var package = new DataPackage();
            package.SetText(share.Text);
            if (!Clipboard.SetContentWithOptions(package, new ClipboardContentOptions { IsAllowedInHistory = false, IsRoamable = false }))
                throw new InvalidOperationException("The clipboard is busy. Try again.");
            Notify("Copied local times.", InfoBarSeverity.Success);
            return Task.CompletedTask;
        }, true), ActionButton("Choose folder & save", async () =>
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
        })), Card(share));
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
