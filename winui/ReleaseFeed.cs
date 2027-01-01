using System.Net;
using System.Net.Http;
using System.Text.Json;

namespace Rusty.Updates;

internal sealed record ReleaseHistory(bool Automatic = false, DateTimeOffset? Attempt = null,
    DateTimeOffset? Checked = null, Version? Latest = null, Version? Announced = null)
{
    public TimeSpan Delay(DateTimeOffset now)
    {
        if (Attempt is not { } last || last > now) return TimeSpan.Zero;
        var interval = Checked == last ? TimeSpan.FromDays(1) : TimeSpan.FromHours(1);
        return now - last >= interval ? TimeSpan.Zero : interval - (now - last);
    }
}

internal sealed class ReleaseFeed
{
    private static readonly HttpClient Client = new(new HttpClientHandler
    {
        AllowAutoRedirect = false, UseCookies = false, MaxResponseHeadersLength = 32
    }) { Timeout = TimeSpan.FromSeconds(12) };

    private readonly string directory;
    private readonly string releases;
    public string Name { get; }
    public Version Running { get; }
    public ReleaseHistory History { get; private set; } = new();

    public ReleaseFeed()
    {
        var assembly = typeof(ReleaseFeed).Assembly.GetName();
        Name = assembly.Name ?? throw new InvalidOperationException("Missing application name.");
        var version = assembly.Version ?? throw new InvalidOperationException("Missing application version.");
        Running = new Version(version.Major, version.Minor, version.Build);
        directory = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            "Rusty", Name + ".WinUI");
        releases = $"https://github.com/rusty-win-tools/{Name}/releases";
    }

    public Uri Page(Version version) => new($"{releases}/tag/v{version}");

    internal Version ParseLocation(string? location)
    {
        var prefix = releases + "/tag/v";
        if (location == null || !location.StartsWith(prefix, StringComparison.Ordinal) ||
            !Version.TryParse(location.AsSpan(prefix.Length), out var version) ||
            version.Major < 1 || version.Build < 0 || version.Revision >= 0 ||
            location != prefix + version)
            throw new InvalidDataException("GitHub did not return a stable release for this app.");
        return version;
    }

    public async Task<Version> LatestAsync(CancellationToken cancellation)
    {
        // Only inspect the public stable-release redirect. Never follow it or fetch an asset.
        using var request = new HttpRequestMessage(HttpMethod.Head, releases + "/latest");
        request.Headers.UserAgent.ParseAdd("Rusty-Update-Check");
        using var response = await Client.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, cancellation);
        if (response.StatusCode is HttpStatusCode.TooManyRequests or HttpStatusCode.Forbidden)
            throw new InvalidDataException("GitHub is limiting requests. Try again later.");
        if (response.StatusCode != HttpStatusCode.Found)
            throw new InvalidDataException($"Could not check GitHub (HTTP {(int)response.StatusCode}). Try again later.");
        return ParseLocation(response.Headers.Location?.OriginalString);
    }

    // Re-read consent under a short lock so a second window cannot restore a stale choice.
    public bool TryRefresh(Func<ReleaseHistory, ReleaseHistory>? change = null)
    {
        try
        {
            string file = Path.Combine(directory, "release-checks.json");
            if (change == null && !File.Exists(file))
            {
                History = new();
                return true;
            }
            Directory.CreateDirectory(directory);
            using var gate = File.Open(file + ".lock", FileMode.OpenOrCreate, FileAccess.Write, FileShare.None);
            var saved = new ReleaseHistory();
            if (File.Exists(file))
            {
                using var input = File.OpenRead(file);
                if (input.Length > 4096) return false;
                saved = JsonSerializer.Deserialize<ReleaseHistory>(input) ?? new();
            }
            History = saved;
            var next = change?.Invoke(saved) ?? saved;
            if (next == saved) return true;
            string temp = file + ".tmp";
            File.WriteAllBytes(temp, JsonSerializer.SerializeToUtf8Bytes(next));
            File.Move(temp, file, overwrite: true);
            History = next;
            return true;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException)
        {
            return false;
        }
    }
}
