using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static RustyPreview.MainWindow;

namespace RustyPreview;

public sealed partial class WorksetsDialog
{
    private string[] attachments = [];
    internal string[] LastDrop { get; set; } = [];
    internal string[]? RequestedInputs { get; set; }
    internal Func<bool, Task<string[]>>? PickInputs { get; set; }

    private static string InputCount(string[] paths) => paths.Length == 1 ? "1 input" : $"{paths.Length} inputs";

    private async Task AttachAsync(bool folder)
    {
        if (PickInputs == null) return;
        IsEnabled = false;
        try
        {
            var paths = await PickInputs(folder);
            if (paths.Length > 0) Attach(paths);
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            Notify(error.Message, InfoBarSeverity.Error);
        }
        finally { IsEnabled = true; }
    }

    private void Attach(string[] paths)
    {
        if (!LocalInputPaths(paths))
        {
            Notify("Choose up to 64 items on local drives. The previous selection is unchanged.", InfoBarSeverity.Warning);
            return;
        }
        attachments = paths;
        if (!readOnly) Message.IsOpen = false;
        Populate();
        Results.Children[^1].StartBringIntoView();
    }

    private void DrawInputs()
    {
        if (PickInputs == null && attachments.Length == 0) return;
        var section = new StackPanel { Spacing = 8, Margin = new(6) };
        var pick = new Button
        {
            Content = attachments.Length == 0 ? "Attach inputs" : "Replace inputs",
            IsEnabled = PickInputs != null
        };
        var files = new MenuFlyoutItem { Text = "Choose files..." };
        var folder = new MenuFlyoutItem { Text = "Choose a folder..." };
        var drop = new MenuFlyoutItem { Text = "Attach last drop", IsEnabled = LastDrop.Length > 0 };
        files.Click += async (_, _) => await AttachAsync(false);
        folder.Click += async (_, _) => await AttachAsync(true);
        drop.Click += (_, _) => Attach(LastDrop);
        pick.Flyout = new MenuFlyout { Items = { files, folder, drop } };
        section.Children.Add(Row(Label(attachments.Length == 0 ? "Optional inputs" : InputCount(attachments)), new Grid(), pick));
        var note = Caption("Saving stores up to 64 local paths in plain text, not file contents. Opening a step never opens these inputs.");
        note.TextWrapping = TextWrapping.Wrap;
        section.Children.Add(note);
        if (attachments.Length > 0)
        {
            var list = new StackPanel { Spacing = 4 };
            foreach (string path in attachments)
            {
                var text = Caption(path);
                ToolTipService.SetToolTip(text, path);
                text.IsTextSelectionEnabled = true;
                list.Children.Add(text);
            }
            var scroll = new ScrollViewer { Content = list, MaxHeight = 110 };
            AutomationProperties.SetName(scroll, "Attached paths");
            section.Children.Add(scroll);
            var review = new Button { Content = "Review inputs", IsEnabled = PickInputs != null };
            review.Click += (_, _) =>
            {
                RequestedInputs = [.. attachments];
                Hide();
            };
            var detach = new Button { Content = "Detach inputs" };
            detach.Click += (_, _) =>
            {
                attachments = [];
                Populate();
            };
            section.Children.Add(new StackPanel { Orientation = Orientation.Horizontal, Spacing = 8, Children = { review, detach } });
        }
        Results.Children.Add(WorksetCard(section));
    }
}
