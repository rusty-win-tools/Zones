using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static RustyPreview.MainWindow;

namespace RustyPreview;

public sealed partial class WorksetsDialog : ContentDialog
{
    private PreviewClient? client;
    private string[] pages = [];
    private string[] pageIcons = [];
    private Workset[] saved = [];
    private string[][] guide = [];
    private readonly List<string> steps = [];
    private int current, cursor, firstMatch;
    private bool readOnly;
    internal int? Destination { get; private set; }

    public WorksetsDialog()
    {
        InitializeComponent();
        Tabs.SelectionChanged += (_, _) =>
        {
            Search.Text = "";
            if (!readOnly) Message.IsOpen = false;
            Populate();
            FocusInput();
        };
        Opened += (_, _) => FocusInput();
    }

    internal async Task PrepareAsync(PreviewClient engine, NavigationViewItem[] navigation, int page)
    {
        client = engine;
        Destination = null;
        current = page;
        Message.IsOpen = false;
        if (pages.Length == 0)
        {
            pages = navigation.Select(item => (string)item.Content).ToArray();
            pageIcons = navigation.Select(item => ((FontIcon)item.Icon).Glyph).ToArray();
            var menu = new MenuFlyout();
            foreach (string name in pages)
            {
                var add = new MenuFlyoutItem { Text = name };
                add.Click += (_, _) =>
                {
                    steps.Add(name);
                    Populate();
                    Results.Children[steps.Count - 1].StartBringIntoView();
                };
                menu.Items.Add(add);
            }
            AddStep.Flyout = menu;
        }
        if (guide.Length == 0) guide = await engine.ReadAsync<string[][]>(new { op = "__guide" });
        try
        {
            saved = await engine.ReadAsync<Workset[]>(new { op = "__worksets" });
            readOnly = false;
        }
        catch (PreviewException error) when (!error.Disconnected)
        {
            readOnly = true;
            saved = [];
            Notify($"Worksets are read-only. {error.Message}", InfoBarSeverity.Error);
        }
        Search.Text = "";
        Populate();
    }

    private void Notify(string text, InfoBarSeverity severity)
    {
        Message.Message = text;
        Message.Severity = severity;
        Message.IsOpen = true;
    }

    private void FocusInput()
    {
        if (Tabs.SelectedItem == BuildTab) DraftName.Focus(FocusState.Programmatic);
        else Search.Focus(FocusState.Programmatic);
    }

    private void SearchChanged(AutoSuggestBox sender, AutoSuggestBoxTextChangedEventArgs args)
    {
        if (args.Reason == AutoSuggestionBoxTextChangeReason.UserInput) Populate();
    }

    private void OpenMatch(AutoSuggestBox sender, AutoSuggestBoxQuerySubmittedEventArgs args)
    {
        if (firstMatch >= 0) OpenPage(firstMatch);
    }

    private void OpenPage(int index)
    {
        Destination = index;
        Hide();
    }

    private static Button Link(UIElement content) => new()
    {
        Content = content, Style = StyleFor("SubtleButtonStyle"), Padding = new(10, 6, 10, 6),
        HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch
    };

    private void Header(string text) =>
        Results.Children.Add(new TextBlock { Text = text, Style = StyleFor("SectionTitle"), Margin = new(2, 6, 0, 2) });

    private void Populate()
    {
        Results.Children.Clear();
        firstMatch = -1;
        bool build = Tabs.SelectedItem == BuildTab;
        Search.Visibility = ShowIf(!build);
        Builder.Visibility = ShowIf(build);
        if (build)
        {
            DrawSteps();
            DrawInputs();
            return;
        }
        ListScroll.ChangeView(null, 0, null, true);
        bool jump = Tabs.SelectedItem == JumpTab;
        Search.PlaceholderText = jump ? "Search pages, worksets and help" :
            Tabs.SelectedItem == GuideTab ? "Search the offline guide" : "Search saved worksets";
        string[] words = Search.Text.Split(' ', StringSplitOptions.RemoveEmptyEntries);
        bool Matches(string text) => words.All(word => text.Contains(word, StringComparison.OrdinalIgnoreCase));
        if (jump)
        {
            for (int i = 0; i < pages.Length; i++)
            {
                if (!Matches(pages[i])) continue;
                if (firstMatch < 0)
                {
                    firstMatch = i;
                    Header("Pages");
                }
                var icon = new FontIcon { Glyph = pageIcons[i], FontSize = 17, Width = 24 };
                var shortcut = Caption(i < 9 ? (i == current ? "Current   ·   " : "") + $"Ctrl+{i + 1}" : i == current ? "Current" : "");
                shortcut.VerticalAlignment = VerticalAlignment.Center;
                var row = Link(Row(icon, Label(pages[i]), shortcut));
                AutomationProperties.SetName(row, pages[i]);
                int index = i;
                row.Click += (_, _) => OpenPage(index);
                Results.Children.Add(row);
            }
        }
        if (jump || Tabs.SelectedItem == SavedTab)
        {
            var matches = saved.Where(set => Matches($"{set.Name} {string.Join(" ", set.Pages)}")).ToArray();
            if (matches.Length > 0) Header("Saved worksets");
            foreach (var set in matches) AddSaved(set);
            if (saved.Length == 0 && words.Length == 0 && !readOnly)
            {
                var create = Link(Row(new FontIcon { Glyph = "\uE710", FontSize = 17, Width = 24 },
                    new StackPanel { Spacing = 3, Children = { Label("Create a workset"), Caption("Save a sequence of pages for later.") } },
                    new FontIcon { Glyph = "\uE76C", FontSize = 13 }));
                AutomationProperties.SetName(create, "Create a workset");
                create.Click += (_, _) => Tabs.SelectedItem = BuildTab;
                Results.Children.Add(WorksetCard(create));
            }
        }
        if (Tabs.SelectedItem == GuideTab || (jump && words.Length > 0))
        {
            var matches = guide.Where(section => Matches($"{section[0]} {section[1]}")).ToArray();
            if (matches.Length > 0 && jump) Header("Offline guide");
            foreach (var section in matches)
            {
                var body = new TextBlock { Text = section[1], TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
                Results.Children.Add(new Expander { Header = section[0], Content = body,
                    HorizontalAlignment = HorizontalAlignment.Stretch, HorizontalContentAlignment = HorizontalAlignment.Stretch });
            }
        }
        if (Results.Children.Count == 0)
            Results.Children.Add(Caption("No matches. Try a different search."));
    }

    private static Border WorksetCard(UIElement content)
    {
        var card = Card(content);
        card.Padding = new(6);
        return card;
    }

    private void AddSaved(Workset set)
    {
        var path = new StackPanel { Spacing = 3, Children = { Label(set.Name), Caption(string.Join("  ›  ", set.Pages)) } };
        if (set.Paths.Length > 0) path.Children.Add(Caption(InputCount(set.Paths)));
        var open = Link(path);
        AutomationProperties.SetName(open, set.Name);
        open.Click += (_, _) =>
        {
            steps.Clear();
            steps.AddRange(set.Pages);
            attachments = set.Paths;
            DraftName.Text = set.Name;
            cursor = 0;
            Tabs.SelectedItem = BuildTab;
        };
        var remove = IconButton("\uE74D", $"Remove {set.Name}");
        var confirm = new MenuFlyoutItem { Text = "Remove saved workset" };
        confirm.Click += async (_, _) => await StoreAsync(new { op = "__remove_set", name = set.Name }, "Workset removed.");
        remove.Flyout = new MenuFlyout { Items = { confirm } };
        Results.Children.Add(WorksetCard(Row(new FontIcon { Glyph = "\uE8F1", FontSize = 18, Width = 28 }, open, remove)));
    }

    private void NameChanged(object sender, TextChangedEventArgs args) => UpdateSave();

    private void UpdateSave()
    {
        string name = DraftName.Text.Trim();
        bool exists = saved.Any(set => set.Name == name);
        SaveButton.Content = exists ? "Replace saved" : "Save";
        SaveButton.IsEnabled = !readOnly && name.Length > 0 && steps.Count > 0 && (exists || saved.Length < 24);
        ToolTipService.SetToolTip(SaveButton, saved.Length >= 24 && !exists ? "Limit of 24 saved worksets reached" : "Save on this PC");
    }

    private void NewDraft(object sender, RoutedEventArgs args)
    {
        cursor = 0;
        steps.Clear();
        attachments = [];
        DraftName.Text = "";
        if (!readOnly) Message.IsOpen = false;
        Populate();
        FocusInput();
    }

    private async void Save(object sender, RoutedEventArgs args) =>
        await StoreAsync(new { op = "__save_set", name = DraftName.Text.Trim(), pages = steps.ToArray(), paths = attachments }, "Workset saved on this PC.");

    private async Task StoreAsync(object request, string success)
    {
        if (client == null || readOnly) return;
        IsEnabled = false;
        try
        {
            saved = await client.ReadAsync<Workset[]>(request);
            Notify(success, InfoBarSeverity.Success);
            Populate();
        }
        catch (PreviewException error) { Notify(error.Message, InfoBarSeverity.Error); }
        finally { IsEnabled = true; }
    }

    private void DrawSteps()
    {
        UpdateSave();
        AddStep.IsEnabled = steps.Count < 24;
        StepCount.Text = steps.Count == 1 ? "1 step" : $"{steps.Count} steps";
        if (steps.Count == 0)
            Results.Children.Add(Card(Caption("Choose Add page to start building your workset.")));
        for (int i = 0; i < steps.Count; i++)
        {
            int index = i;
            int target = Array.IndexOf(pages, steps[i]);
            var open = Link(Label($"{i + 1}.   {steps[i]}"));
            open.IsEnabled = target >= 0;
            if (i == cursor) open.Style = StyleFor("AccentButtonStyle");
            open.Click += (_, _) =>
            {
                cursor = (index + 1) % steps.Count;
                OpenPage(target);
            };
            var up = IconButton("\uE74A", "Move step up");
            var down = IconButton("\uE74B", "Move step down");
            var remove = IconButton("\uE711", "Remove step");
            up.IsEnabled = i > 0;
            down.IsEnabled = i + 1 < steps.Count;
            up.Click += (_, _) => MoveStep(index, index - 1);
            down.Click += (_, _) => MoveStep(index, index + 1);
            remove.Click += (_, _) =>
            {
                steps.RemoveAt(index);
                cursor = Math.Clamp(cursor, 0, Math.Max(0, steps.Count - 1));
                Populate();
            };
            var actions = new StackPanel { Orientation = Orientation.Horizontal, Children = { up, down, remove } };
            Results.Children.Add(Row(new FontIcon { Glyph = "\uE76C", FontSize = 13 }, open, actions));
        }
    }

    private void MoveStep(int from, int to)
    {
        (steps[from], steps[to]) = (steps[to], steps[from]);
        cursor = to;
        Populate();
    }
}
