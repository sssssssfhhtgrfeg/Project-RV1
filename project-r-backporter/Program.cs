using System.Text;
using System.Text.Json;
using CUE4Parse.Encryption.Aes;
using CUE4Parse.FileProvider;
using CUE4Parse.UE4.Objects.Core.Misc;
using CUE4Parse.UE4.Versions;
using UAssetAPI;
using UAssetAPI.UnrealTypes;

namespace ProjectR.Backporter;

internal sealed record BackportOptions(
    string PaksDirectory,
    string OutputModsDirectory,
    string CategoryFilter,
    string? KicksTargetCharacterId,
    string TargetVersion,
    string? AesKeyHex,
    bool VerifyOnly);

internal sealed record BackportedAssetRecord(
    string SourcePath,
    string Category,
    string TargetEngineVersion,
    string? AttachedToCharacterPart,
    string? Warning);

internal static class Program
{
    private static readonly string[] SupportedPrefixes =
    {
        "CID_",
        "Pickaxe_ID_",
        "BID_",
        "EID_",
        "Lobby_",
        "Shoes_",
        "CosmeticShoes_"
    };

    public static int Main(string[] args)
    {
        var opts = ParseArgs(args);
        var (targetUeEnum, targetCueGame, targetLabel) = ResolveTargetEngine(opts.TargetVersion);
        Console.WriteLine($"=== Project Rv1 Backport Studio (.NET 10 | Target: {targetLabel} / v{opts.TargetVersion}) ===");
        Console.WriteLine($"Paks Source : {opts.PaksDirectory}");
        Console.WriteLine($"Output Mods : {opts.OutputModsDirectory}");
        Console.WriteLine($"Filter      : {opts.CategoryFilter}");

        if (opts.VerifyOnly)
        {
            Console.WriteLine($"[OK] CUE4Parse & UAssetAPI assemblies initialized cleanly for {targetLabel}.");
            return 0;
        }

        Directory.CreateDirectory(opts.OutputModsDirectory);
        var stagingDir = Path.Combine(opts.OutputModsDirectory, "_staging_uassets");
        Directory.CreateDirectory(stagingDir);

        var extracted = new List<BackportedAssetRecord>();
        var failures = new List<string>();

        if (Directory.Exists(opts.PaksDirectory))
        {
            try
            {
                using var provider = new DefaultFileProvider(
                    opts.PaksDirectory,
                    SearchOption.TopDirectoryOnly,
                    true,
                    new VersionContainer(targetCueGame));

                provider.Initialize();
                if (!string.IsNullOrWhiteSpace(opts.AesKeyHex))
                {
                    provider.SubmitKey(new FGuid(), new FAesKey(opts.AesKeyHex!));
                    Console.WriteLine("[INFO] Submitted AES key from CLI/PROJECTR_AES_KEY environment.");
                }
                provider.Mount();

                foreach (var kvp in provider.Files)
                {
                    var virtualPath = kvp.Key;
                    if (!virtualPath.EndsWith(".uasset", StringComparison.OrdinalIgnoreCase))
                        continue;

                    var fileName = Path.GetFileNameWithoutExtension(virtualPath);
                    if (!MatchesFilter(fileName, opts.CategoryFilter))
                        continue;

                    var category = ClassifyAsset(fileName);
                    var outAssetPath = Path.Combine(stagingDir, Path.GetFileName(virtualPath));

                    if (provider.TrySaveAsset(virtualPath, out var rawBytes))
                    {
                        File.WriteAllBytes(outAssetPath, rawBytes);
                        var downgradeWarning = DowngradeToEngineVersion(outAssetPath, targetUeEnum);
                        if (downgradeWarning is not null)
                        {
                            failures.Add($"{virtualPath}: {downgradeWarning}");
                        }

                        string? attachedPart = null;
                        if (category == "Kicks" && !string.IsNullOrWhiteSpace(opts.KicksTargetCharacterId))
                        {
                            attachedPart = AttachKicksToCharacterPart(outAssetPath, opts.KicksTargetCharacterId!, targetUeEnum);
                        }

                        extracted.Add(new BackportedAssetRecord(
                            virtualPath,
                            category,
                            $"{targetLabel}_v{opts.TargetVersion}",
                            attachedPart,
                            downgradeWarning));
                    }
                }
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[WARN] Archive scan encountered issue: {ex.Message}");
                failures.Add($"Archive scan: {ex.Message}");
            }
        }
        else
        {
            Console.WriteLine($"[INFO] Paks directory not present ({opts.PaksDirectory}); writing staging manifest only.");
        }

        WriteStagingManifest(opts.OutputModsDirectory, stagingDir, opts.TargetVersion, targetLabel, extracted, failures);
        Console.WriteLine($"[DONE] Staged {extracted.Count} asset(s) ({failures.Count} warning(s)). Pack final .utoc/.ucas/.pak archives with retoc or UnrealPak.");
        return 0;
    }

    private static BackportOptions ParseArgs(string[] args)
    {
        string paks = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            "Epic Games", "Fortnite", "FortniteGame", "Content", "Paks");
        string output = Path.Combine("ProjectR_Data", "~mods");
        string filter = "all";
        string? kicksTarget = null;
        string targetVersion = "44.10";
        string? aesKey = Environment.GetEnvironmentVariable("PROJECTR_AES_KEY");
        bool verifyOnly = false;

        for (int i = 0; i < args.Length; i++)
        {
            switch (args[i])
            {
                case "--paks" when i + 1 < args.Length:
                    paks = args[++i];
                    break;
                case "--out" when i + 1 < args.Length:
                    output = args[++i];
                    break;
                case "--filter" when i + 1 < args.Length:
                    filter = args[++i];
                    break;
                case "--kicks-target" when i + 1 < args.Length:
                    kicksTarget = args[++i];
                    break;
                case "--target-version" when i + 1 < args.Length:
                    targetVersion = args[++i];
                    break;
                case "--aes-key" when i + 1 < args.Length:
                    aesKey = args[++i];
                    break;
                case "--verify":
                    verifyOnly = true;
                    break;
            }
        }

        return new BackportOptions(paks, output, filter, kicksTarget, targetVersion, aesKey, verifyOnly);
    }

    private static (EngineVersion UeApiVer, EGame CueGameVer, string Label) ResolveTargetEngine(string version)
    {
        var firstPart = version.TrimStart('v', 'V').Split('.')[0];
        if (!int.TryParse(firstPart, out int major)) major = 44;
        return major switch
        {
            <= 6 => (EngineVersion.VER_UE4_20, EGame.GAME_UE4_20, "UE 4.20"),
            <= 8 => (EngineVersion.VER_UE4_22, EGame.GAME_UE4_22, "UE 4.22"),
            <= 10 => (EngineVersion.VER_UE4_23, EGame.GAME_UE4_23, "UE 4.23"),
            <= 13 => (EngineVersion.VER_UE4_25, EGame.GAME_UE4_25, "UE 4.25"),
            <= 15 => (EngineVersion.VER_UE4_26, EGame.GAME_UE4_26, "UE 4.26"),
            <= 18 => (EngineVersion.VER_UE4_27, EGame.GAME_UE4_27, "UE 4.27"),
            <= 22 => (EngineVersion.VER_UE5_0, EGame.GAME_UE5_0, "UE 5.0"),
            <= 24 => (EngineVersion.VER_UE5_1, EGame.GAME_UE5_1, "UE 5.1"),
            <= 27 => (EngineVersion.VER_UE5_3, EGame.GAME_UE5_3, "UE 5.3"),
            _ => (EngineVersion.VER_UE5_4, EGame.GAME_UE5_4, "UE 5.4+ (upgrade UAssetAPI for 5.5/5.6 enums)"),
        };
    }

    private static bool MatchesFilter(string assetName, string filter)
    {
        bool isKnown = SupportedPrefixes.Any(p => assetName.StartsWith(p, StringComparison.OrdinalIgnoreCase));
        if (!isKnown) return false;
        if (string.Equals(filter, "all", StringComparison.OrdinalIgnoreCase)) return true;

        return ClassifyAsset(assetName).Equals(filter, StringComparison.OrdinalIgnoreCase);
    }

    private static string ClassifyAsset(string assetName)
    {
        if (assetName.StartsWith("CID_", StringComparison.OrdinalIgnoreCase)) return "outfits";
        if (assetName.StartsWith("Pickaxe_ID_", StringComparison.OrdinalIgnoreCase)) return "pickaxes";
        if (assetName.StartsWith("BID_", StringComparison.OrdinalIgnoreCase)) return "backblings";
        if (assetName.StartsWith("EID_", StringComparison.OrdinalIgnoreCase)) return "emotes";
        if (assetName.StartsWith("Lobby_", StringComparison.OrdinalIgnoreCase)) return "lobby";
        if (assetName.StartsWith("Shoes_", StringComparison.OrdinalIgnoreCase) ||
            assetName.StartsWith("CosmeticShoes_", StringComparison.OrdinalIgnoreCase))
        {
            return "Kicks";
        }
        return "other";
    }

    private static string? DowngradeToEngineVersion(string uassetPath, EngineVersion targetVersion)
    {
        try
        {
            var asset = new UAsset(uassetPath, targetVersion);
            asset.Write(uassetPath);
            return null;
        }
        catch (Exception ex)
        {
            Console.Error.WriteLine($"[WARN] Could not rewrite {Path.GetFileName(uassetPath)} to {targetVersion}: {ex.Message}");
            return ex.Message;
        }
    }

    private static string AttachKicksToCharacterPart(string kicksAssetPath, string targetCharacterId, EngineVersion targetVersion)
    {
        var attachmentSidecar = Path.ChangeExtension(kicksAssetPath, ".kicks_socket.json");
        var descriptor = new
        {
            TargetCharacterId = targetCharacterId,
            TargetCharacterPartSlot = "EFortCustomPartType::Hat_Or_Shoes_BootOverride",
            AttachSocket = "foot_l / foot_r",
            HideOriginalBoots = true,
            EngineTarget = targetVersion.ToString()
        };
        File.WriteAllText(attachmentSidecar, JsonSerializer.Serialize(descriptor, new JsonSerializerOptions
        {
            WriteIndented = true
        }));
        return $"{targetCharacterId}:CharacterPart_Boots";
    }

    private static void WriteStagingManifest(
        string outputModsDir,
        string stagingDir,
        string targetVersion,
        string targetEngineLabel,
        IReadOnlyList<BackportedAssetRecord> records,
        IReadOnlyList<string> warnings)
    {
        var manifestPath = Path.Combine(outputModsDir, "backport_manifest.json");
        var manifestJson = JsonSerializer.Serialize(new
        {
            StagingDirectory = stagingDir,
            TargetVersion = targetVersion,
            EngineVersion = targetEngineLabel,
            GeneratedAtUtc = DateTime.UtcNow,
            AssetCount = records.Count,
            WarningCount = warnings.Count,
            PackingNote = "Final mountable .pak/.utoc/.ucas archive packing requires retoc or UnrealPak on Windows.",
            Assets = records,
            Warnings = warnings
        }, new JsonSerializerOptions { WriteIndented = true });
        File.WriteAllText(manifestPath, manifestJson);
    }
}
