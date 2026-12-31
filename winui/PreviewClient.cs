using System.Diagnostics;
using System.Text;
using System.Text.Json;

namespace RustyPreview;

internal sealed record Workset(string Name, string[] Pages, string[] Paths);

internal sealed class PreviewException(string message, bool disconnected = false) : Exception(message)
{
    internal bool Disconnected { get; } = disconnected;
}

internal sealed class PreviewClient : IAsyncDisposable
{
    private static readonly JsonSerializerOptions ResponseOptions = new() { PropertyNameCaseInsensitive = true };
    private readonly SemaphoreSlim gate = new(1, 1);
    private readonly CancellationTokenSource shutdown = new();
    private Process? process;

    private static Process Start()
    {
        var settings = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "rusty-zones-engine.exe"))
        {
            WorkingDirectory = AppContext.BaseDirectory,
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            StandardInputEncoding = new UTF8Encoding(false),
            StandardOutputEncoding = Encoding.UTF8
        };
        return Process.Start(settings) ?? throw new PreviewException("The Rust engine could not start.", true);
    }

    internal async Task<T> ReadAsync<T>(object request)
    {
        await gate.WaitAsync(shutdown.Token);
        try
        {
            shutdown.Token.ThrowIfCancellationRequested();
            if (process is not { HasExited: false })
            {
                process?.Dispose();
                process = Start();
            }
            // One request owns the pipe through the complete reply. Never replay failed writes.
            await process.StandardInput.WriteLineAsync(JsonSerializer.Serialize(request));
            string? line = await process.StandardOutput.ReadLineAsync(shutdown.Token);
            if (line == null) throw new PreviewException("The Rust engine closed before replying. Try again.", true);
            using var reply = JsonDocument.Parse(line);
            if (reply.RootElement.TryGetProperty("error", out var error))
                throw new PreviewException(error.GetString() ?? "This action could not be completed.");
            if (!reply.RootElement.TryGetProperty("data", out var data))
                throw new PreviewException("The Rust engine returned an invalid response.", true);
            return data.Deserialize<T>(ResponseOptions)
                ?? throw new PreviewException("The Rust engine returned an empty response.");
        }
        catch (Exception error) when (error is IOException or JsonException or System.ComponentModel.Win32Exception)
        {
            throw new PreviewException($"Rust engine unavailable. {error.Message}", true);
        }
        finally { gate.Release(); }
    }

    public async ValueTask DisposeAsync()
    {
        shutdown.Cancel();
        await gate.WaitAsync();
        try
        {
            if (process != null)
            {
                if (!process.HasExited)
                {
                    try { process.StandardInput.Close(); }
                    catch (IOException) when (process.HasExited) { }
                    // Drain a pending large response so Rust can finish cleanly on EOF.
                    await process.StandardOutput.BaseStream.CopyToAsync(Stream.Null);
                    await process.WaitForExitAsync();
                }
                process.Dispose();
            }
        }
        finally { gate.Release(); }
    }
}
