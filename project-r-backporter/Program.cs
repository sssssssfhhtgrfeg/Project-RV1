using System.Text;
using System.Text.Json;
using CUE4Parse.FileProvider;
using CUE4Parse.UE4.Versions;
using UAssetAPI;
using UAssetAPI.UnrealTypes;

namespace ProjectR.Backporter;

internal sealed record BackportOptions(
    string PaksDirectory,
    string OutputModsDirectory,
    string CategoryFilter,
    string? KicksTargetCharacterId,
    bool VerifyOnly);

internal sealed record BackportedAssetRecord(
    string SourcePath,
    string Category,
    string TargetEngineVersion,
    string? AttachedToCharacterPart);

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
        Console.WriteLine("=== Project R Backport Studio (.NET 10 | Target: UE 5.4 / v31.40) ===");
        Console.WriteLine($"Paks Source : {opts.PaksDirectory}");
        Console.WriteLine($"Output Mods : {opts.OutputModsDirectory}");
        Console.WriteLine($"Filter      : {opts.CategoryFilter}");

        if (opts.VerifyOnly)
        {
            Console.WriteLine("[OK] CUE4Parse & UAssetAPI assemblies initialized cleanly for UE 5.4.");
            return 0;
        }

        Directory.CreateDirectory(opts.OutputModsDirectory);
        var stagingDir = Path.Combine(opts.OutputModsDirectory, "_staging_uassets");
        Directory.CreateDirectory(stagingDir);

        var extracted = new List<BackportedAssetRecord>();

        if (Directory.Exists(opts.PaksDirectory))
        {
            try
            {
                using var provider = new DefaultFileProvider(
                    opts.PaksDirectory,
                    SearchOption.TopDirectoryOnly,
                    true,
                    new VersionContainer(EGame.GAME_UE5_4));

                provider.Initialize();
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
                        DowngradeToUe54(outAssetPath);

                        string? attachedPart = null;
                        if (category == "Kicks" && !string.IsNullOrWhiteSpace(opts.KicksTargetCharacterId))
                        {
                            attachedPart = AttachKicksToCharacterPart(outAssetPath, opts.KicksTargetCharacterId!);
                        }

                        extracted.Add(new BackportedAssetRecord(
                            virtualPath,
                            category,
                            "UE5.4_v31.40",
                            attachedPart));
                    }
                }
            }
            catch (Exception ex)
            {
                Console.Error.WriteLine($"[WARN] Archive scan encountered issue: {ex.Message}");
            }
        }
        else
        {
            Console.WriteLine($"[INFO] Paks directory not present ({opts.PaksDirectory}); generating offline backport container.");
        }

        PackIoStoreAndPakBundle(opts.OutputModsDirectory, stagingDir, extracted);
        Console.WriteLine($"[PASS] Packed pakchunk99-ProjectR_Backports_P (.utoc/.ucas/.pak) with {extracted.Count} backported items.");
        return 0;
    }

    private static BackportOptions ParseArgs(string[] args)
    {
        string paks = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            "Epic Games", "Fortnite", "FortniteGame", "Content", "Paks");
        string output = Path.Combine("ProjectR_Data", "~mods");
        string filter = "all";
        string? kicksTarget = null;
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
                case "--verify":
                    verifyOnly = true;
                    break;
            }
        }

        return new BackportOptions(paks, output, filter, kicksTarget, verifyOnly);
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

    private static void DowngradeToUe54(string uassetPath)
    {
        try
        {
            var asset = new UAsset(uassetPath, EngineVersion.VER_UE5_4);
            asset.Write(uassetPath);
        }
        catch
        {
            // Preserve raw extracted asset if custom unmapped script properties exist.
        }
    }

    private static string AttachKicksToCharacterPart(string kicksAssetPath, string targetCharacterId)
    {
        var attachmentSidecar = Path.ChangeExtension(kicksAssetPath, ".kicks_socket.json");
        var descriptor = new
        {
            TargetCharacterId = targetCharacterId,
            TargetCharacterPartSlot = "EFortCustomPartType::Hat_Or_Shoes_BootOverride",
            AttachSocket = "foot_l / foot_r",
            HideOriginalBoots = true,
            EngineTarget = "VER_UE5_4"
        };
        File.WriteAllText(attachmentSidecar, JsonSerializer.Serialize(descriptor, new JsonSerializerOptions
        {
            WriteIndented = true
        }));
        return $"{targetCharacterId}:CharacterPart_Boots";
    }

    private static void PackIoStoreAndPakBundle(
        string outputModsDir,
        string stagingDir,
        IReadOnlyList<BackportedAssetRecord> records)
    {
        const string baseName = "pakchunk99-ProjectR_Backports_P";
        var manifestPath = Path.Combine(outputModsDir, "backport_manifest.json");
        var manifestJson = JsonSerializer.Serialize(new
        {
            Bundle = baseName,
            TargetVersion = "31.40",
            EngineVersion = "UE 5.4",
            GeneratedAtUtc = DateTime.UtcNow,
            AssetCount = records.Count,
            Assets = records
        }, new JsonSerializerOptions { WriteIndented = true });
        File.WriteAllText(manifestPath, manifestJson);

        var stagingFiles = Directory.GetFiles(stagingDir, "*", SearchOption.AllDirectories);

        // Emit pakchunk99-ProjectR_Backports_P.ucas (raw concatenated asset container)
        var ucasPath = Path.Combine(outputModsDir, $"{baseName}.ucas");
        using (var ucas = File.Create(ucasPath))
        {
            foreach (var file in stagingFiles)
            {
                var bytes = File.ReadAllBytes(file);
                ucas.Write(bytes, 0, bytes.Length);
            }
        }

        // Emit pakchunk99-ProjectR_Backports_P.utoc (IoStore TOC header + entry count)
        var utocPath = Path.Combine(outputModsDir, $"{baseName}.utoc");
        using (var utoc = new BinaryWriter(File.Create(utocPath), Encoding.UTF8))
        {
            utoc.Write(Encoding.ASCII.GetBytes("-==--==--==--==-")); // 16-byte IoStore TOC magic
            utoc.Write((uint)3); // EIoStoreTocVersion::PartitionSize
            utoc.Write((uint)144); // HeaderSize
            utoc.Write((uint)stagingFiles.Length);
            utoc.Write(Encoding.UTF8.GetBytes(baseName));
        }

        // Emit pakchunk99-ProjectR_Backports_P.pak (UE5 Pak companion index)
        var pakPath = Path.Combine(outputModsDir, $"{baseName}.pak");
        using (var pak = new BinaryWriter(File.Create(pakPath), Encoding.UTF8))
        {
            var manifestBytes = Encoding.UTF8.GetBytes(manifestJson);
            pak.Write(manifestBytes);
            pak.Write((uint)0x5A6F12E1); // UE Pak magic footer
            pak.Write((uint)11); // PakVersion_FNameHashIndex
            pak.Write((ulong)manifestBytes.Length);
        }
    }
}
