using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Documents;
using Windows.Foundation;

namespace RustyPreview;

internal static class RustyUi
{
    private const double Gap = 12;
    private static Style Resource(string name) => (Style)Application.Current.Resources[name];

    internal static Panel Toolbar(params UIElement[] items)
    {
        var panel = new ActionStrip();
        foreach (var item in items) panel.Children.Add(item);
        return panel;
    }

    internal static Grid Pair(FrameworkElement left, FrameworkElement right,
        double breakpoint = 760, double leftWeight = 1)
    {
        var grid = Cells((left, leftWeight), (right, 1));
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.SizeChanged += (_, args) =>
        {
            bool stack = args.NewSize.Width < breakpoint;
            if (stack == (Grid.GetRow(right) == 1)) return;
            Grid.SetColumnSpan(left, stack ? 2 : 1);
            Grid.SetColumnSpan(right, stack ? 2 : 1);
            Grid.SetColumn(right, stack ? 0 : 1);
            Grid.SetRow(right, stack ? 1 : 0);
            grid.RowSpacing = stack ? Gap : 0;
        };
        return grid;
    }

    internal static Grid Tiles(IEnumerable<FrameworkElement> items, double minWidth = 210, int maxColumns = 4)
    {
        var grid = new Grid { ColumnSpacing = Gap, RowSpacing = Gap };
        var tiles = items.ToArray();
        if (tiles.Length == 0) return grid;
        foreach (var tile in tiles) grid.Children.Add(tile);

        void Fit(double width)
        {
            int count = tiles.Length;
            int columns = Math.Clamp((int)((width + Gap) / (minWidth + Gap)), 1, Math.Min(count, maxColumns));
            if (columns == grid.ColumnDefinitions.Count) return;
            grid.ColumnDefinitions.Clear();
            grid.RowDefinitions.Clear();
            for (int i = 0; i < columns; i++) grid.ColumnDefinitions.Add(new ColumnDefinition());
            for (int i = 0; i < count; i++)
            {
                if (i % columns == 0) grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
                Grid.SetColumn(tiles[i], i % columns);
                Grid.SetRow(tiles[i], i / columns);
            }
        }
        Fit(minWidth);
        grid.SizeChanged += (_, args) => Fit(args.NewSize.Width);
        return grid;
    }

    internal static Grid Cells(params (FrameworkElement Element, double Weight)[] columns)
    {
        var grid = new Grid { ColumnSpacing = Gap };
        foreach (var (element, weight) in columns)
        {
            Grid.SetColumn(element, grid.ColumnDefinitions.Count);
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(weight, GridUnitType.Star) });
            grid.Children.Add(element);
        }
        return grid;
    }

    internal static TextBlock Cell(string text, bool numeric = false, bool muted = false)
    {
        var cell = new TextBlock
        {
            Text = text, TextTrimming = TextTrimming.CharacterEllipsis,
            VerticalAlignment = VerticalAlignment.Center,
            TextAlignment = numeric ? TextAlignment.Right : TextAlignment.Left
        };
        if (muted) cell.Style = Resource("Caption");
        if (numeric) Typography.SetNumeralAlignment(cell, FontNumeralAlignment.Tabular);
        cell.IsTextTrimmedChanged += (sender, _) =>
            ToolTipService.SetToolTip(sender, sender.IsTextTrimmed ? sender.Text : null);
        return cell;
    }

    internal static Border Inset(UIElement content) => new() { Style = Resource("Inset"), Child = content };

    internal static Border Metric(string label, string value, string? hint = null)
    {
        var number = Cell(value);
        number.Style = Resource("SectionTitle");
        number.FontSize = 22;
        Typography.SetNumeralAlignment(number, FontNumeralAlignment.Tabular);
        var content = new StackPanel { Spacing = 4, Children = { Cell(label, muted: true), number } };
        if (!string.IsNullOrWhiteSpace(hint)) content.Children.Add(Cell(hint, muted: true));
        return new Border { Style = Resource("Card"), Child = content };
    }

    internal static Border Badge(string text) => new()
    {
        Style = Resource("Inset"), Child = Cell(text, muted: true),
        HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Center,
        Padding = new Thickness(9, 3, 9, 3), CornerRadius = new CornerRadius(12)
    };

    internal static Border Empty(string glyph, string title, string description)
    {
        var icon = new FontIcon { Glyph = glyph, FontSize = 20, VerticalAlignment = VerticalAlignment.Center };
        AutomationProperties.SetAccessibilityView(icon, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        var message = new StackPanel
        {
            Spacing = 4,
            Children =
            {
                new TextBlock { Text = title, Style = Resource("SectionTitle"), TextWrapping = TextWrapping.Wrap },
                new TextBlock { Text = description, Style = Resource("Caption"), TextWrapping = TextWrapping.Wrap,
                    TextTrimming = TextTrimming.None }
            }
        };
        var row = new Grid { ColumnSpacing = Gap, Children = { icon, message } };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        Grid.SetColumn(message, 1);
        return new Border { Style = Resource("Card"), Child = row, VerticalAlignment = VerticalAlignment.Top };
    }
}

internal sealed partial class ActionStrip : Panel
{
    private const double Gap = 8;

    protected override Size MeasureOverride(Size availableSize) => Layout(availableSize, false);

    protected override Size ArrangeOverride(Size finalSize)
    {
        Layout(finalSize, true);
        return finalSize;
    }

    private Size Layout(Size bounds, bool arrange)
    {
        double x = 0, y = 0, rowHeight = 0, width = 0;
        foreach (var child in Children)
        {
            if (child.Visibility == Visibility.Collapsed) continue;
            if (!arrange) child.Measure(bounds);
            var size = child.DesiredSize;
            if (x > 0 && x + size.Width > bounds.Width)
            {
                x = 0;
                y += rowHeight + Gap;
                rowHeight = 0;
            }
            if (arrange) child.Arrange(new Rect(x, y, size.Width, size.Height));
            rowHeight = Math.Max(rowHeight, size.Height);
            width = Math.Max(width, x + size.Width);
            x += size.Width + Gap;
        }
        return new Size(width, y + rowHeight);
    }
}
