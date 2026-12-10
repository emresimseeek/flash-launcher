using System.Text;

namespace Flash.Kit.Display;

/// <summary>
/// The window-title layer of the Key Visualizer's shield: a list of sign-in, password and private-mode
/// words in several languages. It backs up the focused field's own password flag, which some pages and
/// apps do not set.
/// </summary>
public static class SensitiveTitles
{
    // Written in folded form: lower case, no accents, every separator a single space.
    private static readonly string[] _keywords =
    [
        "password",
        "passcode",
        "1password",
        "bitwarden",
        "keepass",
        "lastpass",
        "credential",
        "sign in",
        "signin",
        "log in",
        "login",
        "log on",
        "logon",
        "incognito",
        "inprivate",
        "private",
        "uac",
        "security",
        "vault",
        "authenticator",
        "giris yap",
        "oturum ac",
        "sifre",
        "parola",
        "anmelden",
        "anmeldung",
        "kennwort",
        "passwort",
        "connexion",
        "se connecter",
        "mot de passe",
        "iniciar sesion",
        "contrasena",
    ];

    /// <summary>True when <paramref name="title"/> contains one of the keywords after folding.</summary>
    public static bool Matches(string? title)
    {
        if (string.IsNullOrWhiteSpace(title))
        {
            return false;
        }
        var folded = Fold(title);
        foreach (var keyword in _keywords)
        {
            if (folded.Contains(keyword, StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }

    /// <summary>Lower case without accents, with every run of separators and punctuation as one space, so
    /// "Sign-In", "sign  in" and "SIGN IN" read the same.</summary>
    public static string Fold(string title)
    {
        ArgumentNullException.ThrowIfNull(title);
        var folded = new StringBuilder(title.Length);
        var pendingSpace = false;
        foreach (var c in title)
        {
            if (char.IsWhiteSpace(c) || char.IsPunctuation(c) || char.IsSeparator(c) || char.IsSymbol(c))
            {
                pendingSpace = folded.Length > 0;
                continue;
            }
            if (pendingSpace)
            {
                _ = folded.Append(' ');
                pendingSpace = false;
            }
            _ = folded.Append(Plain(c));
        }
        return folded.ToString();
    }

    // Accented letters of the supported languages map to their plain forms in both cases; anything else is
    // lowered with the invariant rules, so the current culture (Turkish dotted and dotless i) never matters.
    private static char Plain(char c) => c switch
    {
        'İ' or 'ı' or 'Í' or 'í' or 'Ì' or 'ì' or 'Î' or 'î' or 'Ï' or 'ï' => 'i',
        'Ş' or 'ş' => 's',
        'Ç' or 'ç' => 'c',
        'Ğ' or 'ğ' => 'g',
        'Ö' or 'ö' or 'Ó' or 'ó' or 'Ò' or 'ò' or 'Ô' or 'ô' => 'o',
        'Ü' or 'ü' or 'Ú' or 'ú' or 'Ù' or 'ù' or 'Û' or 'û' => 'u',
        'É' or 'é' or 'È' or 'è' or 'Ê' or 'ê' or 'Ë' or 'ë' => 'e',
        'Á' or 'á' or 'À' or 'à' or 'Â' or 'â' or 'Ä' or 'ä' => 'a',
        'Ñ' or 'ñ' => 'n',
        _ => char.ToLowerInvariant(c),
    };
}
