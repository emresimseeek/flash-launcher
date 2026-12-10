/** Static Unicode symbol catalogue and pure-JS search/formatting helpers (Box-safe). */

export type SymbolCategory =
  | "Arrows"
  | "Math"
  | "Currency"
  | "Keys"
  | "Punctuation"
  | "Checks"
  | "Greek"
  | "Fractions"
  | "Box";

export interface SymbolEntry {
  readonly id: string;
  readonly char: string;
  readonly codePoint: number;
  readonly name: string;
  readonly category: SymbolCategory;
  readonly htmlEntity?: string;
  readonly aliases: readonly string[];
  readonly popular?: boolean;
}

function sym(
  id: string,
  char: string,
  name: string,
  category: SymbolCategory,
  aliases: readonly string[],
  htmlEntity?: string,
  popular = false,
): SymbolEntry {
  const codePoint = char.codePointAt(0) ?? 0;
  return htmlEntity !== undefined
    ? { id, char, codePoint, name, category, htmlEntity, aliases, popular }
    : { id, char, codePoint, name, category, aliases, popular };
}

/** Curated catalogue of 180+ Unicode symbols across 9 categories. */
export const SYMBOLS: readonly SymbolEntry[] = [
  // Arrows
  sym("arr-right", "\u2192", "Rightwards Arrow", "Arrows", ["->", "right", "next", "arrow"], "&rarr;", true),
  sym("arr-left", "\u2190", "Leftwards Arrow", "Arrows", ["<-", "left", "back", "arrow"], "&larr;", true),
  sym("arr-up", "\u2191", "Upwards Arrow", "Arrows", ["up", "north", "arrow"], "&uarr;", true),
  sym("arr-down", "\u2193", "Downwards Arrow", "Arrows", ["down", "south", "arrow"], "&darr;", true),
  sym("arr-lr", "\u2194", "Left Right Arrow", "Arrows", ["<->", "horizontal", "both"], "&harr;", true),
  sym("arr-ud", "\u2195", "Up Down Arrow", "Arrows", ["vertical", "resize"], undefined, false),
  sym("arr-ne", "\u2197", "North East Arrow", "Arrows", ["ne", "external", "open", "diagonal"], "&nearr;", true),
  sym("arr-se", "\u2198", "South East Arrow", "Arrows", ["se", "diagonal"], "&searr;", false),
  sym("arr-sw", "\u2199", "South West Arrow", "Arrows", ["sw", "diagonal"], "&swarr;", false),
  sym("arr-nw", "\u2196", "North West Arrow", "Arrows", ["nw", "diagonal"], "&nwarr;", false),
  sym("arr-dbl-right", "\u21D2", "Rightwards Double Arrow", "Arrows", ["=>", "implies", "fat arrow"], "&rArr;", true),
  sym("arr-dbl-left", "\u21D0", "Leftwards Double Arrow", "Arrows", ["<=", "implied by"], "&lArr;", false),
  sym("arr-dbl-lr", "\u21D4", "Left Right Double Arrow", "Arrows", ["<=>", "iff", "equivalent"], "&hArr;", false),
  sym("arr-hook-left", "\u21A9", "Leftwards Arrow with Hook", "Arrows", ["return", "reply", "undo"], "&larrhk;", false),
  sym("arr-hook-right", "\u21AA", "Rightwards Arrow with Hook", "Arrows", ["forward", "indent"], "&rarrhk;", false),
  sym("arr-ccw", "\u21BA", "Anticlockwise Open Circle Arrow", "Arrows", ["undo", "rotate left", "refresh"], "&olarr;", false),
  sym("arr-cw", "\u21BB", "Clockwise Open Circle Arrow", "Arrows", ["redo", "rotate right", "reload"], "&orarr;", true),
  sym("arr-heavy-right", "\u279C", "Heavy Round-Tipped Rightwards Arrow", "Arrows", ["bold arrow", "bullet arrow"], undefined, false),
  sym("arr-wide-right", "\u2794", "Heavy Wide-Headed Rightwards Arrow", "Arrows", ["wide arrow"], undefined, false),
  sym("arr-tri-right", "\u27A4", "Black Rightwards Arrowhead", "Arrows", ["pointer", "chevron"], undefined, false),
  sym("arr-long-right", "\u27F6", "Long Rightwards Arrow", "Arrows", ["-->", "long arrow"], "&xrarr;", false),
  sym("arr-long-left", "\u27F5", "Long Leftwards Arrow", "Arrows", ["<--", "long arrow"], "&xlarr;", false),
  sym("arr-long-lr", "\u27F7", "Long Left Right Arrow", "Arrows", ["<-->"], "&xharr;", false),
  sym("arr-swap-h", "\u21C4", "Rightwards Arrow Over Leftwards Arrow", "Arrows", ["swap", "exchange"], "&rlarr;", false),
  sym("arr-swap-v", "\u21C5", "Upwards Arrow Leftwards of Downwards Arrow", "Arrows", ["sort", "reorder"], "&udarr;", false),

  // Keys (macOS & Keyboard)
  sym("key-cmd", "\u2318", "Place of Interest Sign (Command)", "Keys", ["cmd", "command", "clover", "mac", "apple"], undefined, true),
  sym("key-opt", "\u2325", "Option Key", "Keys", ["opt", "option", "alt", "mac"], undefined, true),
  sym("key-ctrl", "\u2303", "Up Arrowhead (Control)", "Keys", ["ctrl", "control", "caret", "mac"], undefined, true),
  sym("key-shift", "\u21E7", "Upwards White Arrow (Shift)", "Keys", ["shift", "mac"], undefined, true),
  sym("key-caps", "\u21EA", "Upwards White Arrow from Bar (Caps Lock)", "Keys", ["caps", "capslock"], undefined, false),
  sym("key-esc", "\u238B", "Broken Circle with Northwest Arrow (Escape)", "Keys", ["esc", "escape"], undefined, true),
  sym("key-return", "\u23CE", "Return Symbol", "Keys", ["enter", "return", "newline"], undefined, true),
  sym("key-backspace", "\u232B", "Erase to the Left (Backspace)", "Keys", ["backspace", "delete"], undefined, true),
  sym("key-delete", "\u2326", "Erase to the Right (Forward Delete)", "Keys", ["del", "forward delete"], undefined, false),
  sym("key-tab", "\u21E5", "Rightwards Arrow to Bar (Tab)", "Keys", ["tab", "indent"], undefined, true),
  sym("key-backtab", "\u21E4", "Leftwards Arrow to Bar (Backtab)", "Keys", ["shift tab", "outdent"], undefined, false),
  sym("key-pageup", "\u21DE", "Upwards Arrow with Double Stroke (Page Up)", "Keys", ["pgup", "page up"], undefined, false),
  sym("key-pagedown", "\u21DF", "Downwards Arrow with Double Stroke (Page Down)", "Keys", ["pgdn", "page down"], undefined, false),
  sym("key-space", "\u2423", "Open Box (Space)", "Keys", ["space", "spacebar"], undefined, false),
  sym("key-eject", "\u23CF", "Eject Symbol", "Keys", ["eject", "media"], undefined, false),

  // Punctuation & Typography
  sym("punc-mdash", "\u2014", "Em Dash", "Punctuation", ["--", "---", "emdash", "dash"], "&mdash;", true),
  sym("punc-ndash", "\u2013", "En Dash", "Punctuation", ["-", "endash", "range"], "&ndash;", true),
  sym("punc-ellipsis", "\u2026", "Horizontal Ellipsis", "Punctuation", ["...", "dots", "ellipsis"], "&hellip;", true),
  sym("punc-middot", "\u00B7", "Middle Dot", "Punctuation", ["dot", "interpunct", "separator"], "&middot;", true),
  sym("punc-bullet", "\u2022", "Bullet", "Punctuation", ["bullet", "list", "dot"], "&bull;", true),
  sym("punc-tri-bullet", "\u2023", "Triangular Bullet", "Punctuation", ["bullet", "triangle"], undefined, false),
  sym("punc-white-bullet", "\u25E6", "White Bullet", "Punctuation", ["bullet", "hollow"], undefined, false),
  sym("punc-section", "\u00A7", "Section Sign", "Punctuation", ["section", "legal", "silcrow"], "&sect;", true),
  sym("punc-pilcrow", "\u00B6", "Pilcrow Sign", "Punctuation", ["paragraph", "pilcrow"], "&para;", false),
  sym("punc-dagger", "\u2020", "Dagger", "Punctuation", ["dagger", "footnote"], "&dagger;", false),
  sym("punc-ddagger", "\u2021", "Double Dagger", "Punctuation", ["double dagger", "footnote"], "&Dagger;", false),
  sym("punc-copy", "\u00A9", "Copyright Sign", "Punctuation", ["(c)", "copyright"], "&copy;", true),
  sym("punc-reg", "\u00AE", "Registered Sign", "Punctuation", ["(r)", "registered"], "&reg;", true),
  sym("punc-tm", "\u2122", "Trade Mark Sign", "Punctuation", ["tm", "trademark"], "&trade;", true),
  sym("punc-sm", "\u2120", "Service Mark", "Punctuation", ["sm", "servicemark"], undefined, false),
  sym("punc-deg", "\u00B0", "Degree Sign", "Punctuation", ["deg", "degree", "temp", "angle"], "&deg;", true),
  sym("punc-iquest", "\u00BF", "Inverted Question Mark", "Punctuation", ["spanish", "question"], "&iquest;", false),
  sym("punc-iexcl", "\u00A1", "Inverted Exclamation Mark", "Punctuation", ["spanish", "exclamation"], "&iexcl;", false),
  sym("punc-laquo", "\u00AB", "Left-Pointing Double Angle Quotation Mark", "Punctuation", ["<<", "guillemet"], "&laquo;", false),
  sym("punc-raquo", "\u00BB", "Right-Pointing Double Angle Quotation Mark", "Punctuation", [">>", "guillemet"], "&raquo;", false),
  sym("punc-lsaquo", "\u2039", "Single Left-Pointing Angle Quotation Mark", "Punctuation", ["guillemet"], "&lsaquo;", false),
  sym("punc-rsaquo", "\u203A", "Single Right-Pointing Angle Quotation Mark", "Punctuation", ["guillemet"], "&rsaquo;", false),
  sym("punc-ldquo", "\u201C", "Left Double Quotation Mark", "Punctuation", ["quote", "curly quote"], "&ldquo;", false),
  sym("punc-rdquo", "\u201D", "Right Double Quotation Mark", "Punctuation", ["quote", "curly quote"], "&rdquo;", false),
  sym("punc-lsquo", "\u2018", "Left Single Quotation Mark", "Punctuation", ["quote", "apostrophe"], "&lsquo;", false),
  sym("punc-rsquo", "\u2019", "Right Single Quotation Mark", "Punctuation", ["quote", "apostrophe"], "&rsquo;", false),
  sym("punc-prime", "\u2032", "Prime", "Punctuation", ["feet", "minutes", "derivative"], "&prime;", false),
  sym("punc-dprime", "\u2033", "Double Prime", "Punctuation", ["inches", "seconds"], "&Prime;", false),
  sym("punc-ref", "\u203B", "Reference Mark", "Punctuation", ["kome", "note"], undefined, false),
  sym("punc-interrobang", "\u203D", "Interrobang", "Punctuation", ["?!", "!?", "interrobang"], undefined, false),
  sym("punc-nbhyphen", "\u2011", "Non-Breaking Hyphen", "Punctuation", ["hyphen", "nonbreaking"], undefined, false),

  // Math
  sym("math-pm", "\u00B1", "Plus-Minus Sign", "Math", ["+-", "plus minus", "tolerance"], "&plusmn;", true),
  sym("math-times", "\u00D7", "Multiplication Sign", "Math", ["*", "x", "multiply", "times"], "&times;", true),
  sym("math-div", "\u00F7", "Division Sign", "Math", ["/", "divide", "obelus"], "&divide;", true),
  sym("math-neq", "\u2260", "Not Equal To", "Math", ["!=", "<>", "not equal"], "&ne;", true),
  sym("math-approx", "\u2248", "Almost Equal To", "Math", ["~=", "approx", "approximately"], "&asymp;", true),
  sym("math-equiv", "\u2261", "Identical To", "Math", ["===", "identical", "congruent"], "&equiv;", false),
  sym("math-le", "\u2264", "Less-Than or Equal To", "Math", ["<=", "lte", "less equal"], "&le;", true),
  sym("math-ge", "\u2265", "Greater-Than or Equal To", "Math", [">=", "gte", "greater equal"], "&ge;", true),
  sym("math-ll", "\u226A", "Much Less-Than", "Math", ["<<", "much less"], "&Lt;", false),
  sym("math-gg", "\u226B", "Much Greater-Than", "Math", [">>", "much greater"], "&Gt;", false),
  sym("math-inf", "\u221E", "Infinity", "Math", ["inf", "infinity", "forever"], "&infin;", true),
  sym("math-sqrt", "\u221A", "Square Root", "Math", ["sqrt", "radical", "root"], "&radic;", true),
  sym("math-sum", "\u2211", "N-Ary Summation", "Math", ["sum", "sigma", "total"], "&sum;", true),
  sym("math-prod", "\u220F", "N-Ary Product", "Math", ["product", "pi"], "&prod;", false),
  sym("math-int", "\u222B", "Integral", "Math", ["integral", "calculus"], "&int;", false),
  sym("math-part", "\u2202", "Partial Differential", "Math", ["partial", "del", "derivative"], "&part;", false),
  sym("math-nabla", "\u2207", "Nabla", "Math", ["gradient", "del", "nabla"], "&nabla;", false),
  sym("math-delta", "\u2206", "Increment", "Math", ["delta", "change", "diff"], undefined, false),
  sym("math-in", "\u2208", "Element Of", "Math", ["in", "element", "member", "set"], "&isin;", false),
  sym("math-notin", "\u2209", "Not an Element Of", "Math", ["not in", "set"], "&notin;", false),
  sym("math-sub", "\u2282", "Subset Of", "Math", ["subset", "set"], "&sub;", false),
  sym("math-sup", "\u2283", "Superset Of", "Math", ["superset", "set"], "&sup;", false),
  sym("math-sube", "\u2286", "Subset of or Equal To", "Math", ["subset equal"], "&sube;", false),
  sym("math-supe", "\u2287", "Superset of or Equal To", "Math", ["superset equal"], "&supe;", false),
  sym("math-cup", "\u222A", "Union", "Math", ["union", "or", "set"], "&cup;", false),
  sym("math-cap", "\u2229", "Intersection", "Math", ["intersection", "and", "set"], "&cap;", false),
  sym("math-empty", "\u2205", "Empty Set", "Math", ["null", "empty set", "void"], "&empty;", false),
  sym("math-forall", "\u2200", "For All", "Math", ["forall", "universal", "logic"], "&forall;", false),
  sym("math-exists", "\u2203", "There Exists", "Math", ["exists", "existential", "logic"], "&exist;", false),
  sym("math-not", "\u00AC", "Not Sign", "Math", ["not", "negation", "logic"], "&not;", false),
  sym("math-and", "\u2227", "Logical And", "Math", ["and", "conjunction", "logic"], "&and;", false),
  sym("math-or", "\u2228", "Logical Or", "Math", ["or", "disjunction", "logic"], "&or;", false),
  sym("math-xor", "\u2295", "Circled Plus (XOR)", "Math", ["xor", "direct sum"], "&oplus;", false),
  sym("math-otimes", "\u2297", "Circled Times (Tensor)", "Math", ["tensor", "times"], "&otimes;", false),
  sym("math-perp", "\u22A5", "Up Tack (Perpendicular)", "Math", ["perp", "orthogonal", "bottom"], "&perp;", false),
  sym("math-parallel", "\u2225", "Parallel To", "Math", ["parallel", "norm"], "&parallel;", false),
  sym("math-angle", "\u2220", "Angle", "Math", ["angle", "geometry"], "&ang;", false),
  sym("math-permille", "\u2030", "Per Mille Sign", "Math", ["permille", "0/00"], "&permil;", false),
  sym("math-prop", "\u221D", "Proportional To", "Math", ["proportional", "alpha"], "&prop;", false),
  sym("math-therefore", "\u2234", "Therefore", "Math", ["therefore", "proof"], "&there4;", false),
  sym("math-because", "\u2235", "Because", "Math", ["because", "since"], "&because;", false),
  sym("math-cdot", "\u22C5", "Dot Operator", "Math", ["dot", "multiply"], "&sdot;", false),

  // Currency
  sym("cur-usd", "$", "Dollar Sign", "Currency", ["usd", "dollar"], undefined, true),
  sym("cur-eur", "\u20AC", "Euro Sign", "Currency", ["eur", "euro"], "&euro;", true),
  sym("cur-gbp", "\u00A3", "Pound Sign", "Currency", ["gbp", "pound", "sterling"], "&pound;", true),
  sym("cur-yen", "\u00A5", "Yen Sign", "Currency", ["jpy", "cny", "yen", "yuan"], "&yen;", true),
  sym("cur-try", "\u20BA", "Turkish Lira Sign", "Currency", ["try", "tl", "lira", "turkish"], undefined, true),
  sym("cur-inr", "\u20B9", "Indian Rupee Sign", "Currency", ["inr", "rupee"], undefined, false),
  sym("cur-rub", "\u20BD", "Ruble Sign", "Currency", ["rub", "ruble"], undefined, false),
  sym("cur-krw", "\u20A9", "Won Sign", "Currency", ["krw", "won"], undefined, false),
  sym("cur-btc", "\u20BF", "Bitcoin Sign", "Currency", ["btc", "bitcoin", "crypto"], undefined, true),
  sym("cur-cent", "\u00A2", "Cent Sign", "Currency", ["cent", "cents"], "&cent;", false),
  sym("cur-generic", "\u00A4", "Currency Sign", "Currency", ["currency"], "&curren;", false),
  sym("cur-ils", "\u20AA", "New Sheqel Sign", "Currency", ["ils", "shekel"], undefined, false),
  sym("cur-vnd", "\u20AB", "Dong Sign", "Currency", ["vnd", "dong"], undefined, false),
  sym("cur-php", "\u20B1", "Peso Sign", "Currency", ["php", "peso"], undefined, false),
  sym("cur-ngn", "\u20A6", "Naira Sign", "Currency", ["ngn", "naira"], undefined, false),
  sym("cur-uah", "\u20B4", "Hryvnia Sign", "Currency", ["uah", "hryvnia"], undefined, false),
  sym("cur-kzt", "\u20B8", "Tenge Sign", "Currency", ["kzt", "tenge"], undefined, false),
  sym("cur-thb", "\u0E3F", "Thai Currency Symbol Baht", "Currency", ["thb", "baht"], undefined, false),

  // Checks, Stars & Shapes
  sym("chk-check", "\u2713", "Check Mark", "Checks", ["check", "tick", "ok", "done", "yes"], "&check;", true),
  sym("chk-heavy-check", "\u2714", "Heavy Check Mark", "Checks", ["check", "bold", "done", "yes"], undefined, true),
  sym("chk-ballot-x", "\u2717", "Ballot X", "Checks", ["cross", "no", "fail", "x"], undefined, true),
  sym("chk-heavy-x", "\u2718", "Heavy Ballot X", "Checks", ["cross", "no", "fail", "bold"], undefined, false),
  sym("chk-mult-x", "\u2715", "Multiplication X", "Checks", ["close", "cancel", "x"], undefined, false),
  sym("chk-warn", "\u26A0", "Warning Sign", "Checks", ["warning", "alert", "caution"], undefined, true),
  sym("chk-zap", "\u26A1", "High Voltage Sign", "Checks", ["flash", "lightning", "fast", "bolt"], undefined, true),
  sym("chk-star-black", "\u2605", "Black Star", "Checks", ["star", "rating", "favorite"], "&starf;", true),
  sym("chk-star-white", "\u2606", "White Star", "Checks", ["star", "outline", "rating"], "&star;", false),
  sym("chk-spark-black", "\u2726", "Black Four Pointed Star", "Checks", ["sparkle", "ai", "star"], undefined, false),
  sym("chk-spark-white", "\u2727", "White Four Pointed Star", "Checks", ["sparkle", "star"], undefined, false),
  sym("chk-circle-black", "\u25CF", "Black Circle", "Checks", ["dot", "circle", "filled"], undefined, false),
  sym("chk-circle-white", "\u25CB", "White Circle", "Checks", ["circle", "outline"], undefined, false),
  sym("chk-fisheye", "\u25C9", "Fisheye", "Checks", ["radio", "target", "bullseye"], undefined, false),
  sym("chk-square-black", "\u25A0", "Black Square", "Checks", ["square", "stop", "filled"], undefined, false),
  sym("chk-square-white", "\u25A1", "White Square", "Checks", ["square", "box", "checkbox"], undefined, false),
  sym("chk-tri-up", "\u25B2", "Black Up-Pointing Triangle", "Checks", ["triangle", "up", "sort"], undefined, false),
  sym("chk-tri-down", "\u25BC", "Black Down-Pointing Triangle", "Checks", ["triangle", "down", "dropdown"], undefined, false),
  sym("chk-diamond", "\u25C6", "Black Diamond", "Checks", ["diamond", "rhombus"], undefined, false),
  sym("chk-spade", "\u2660", "Black Spade Suit", "Checks", ["spade", "cards"], "&spades;", false),
  sym("chk-heart", "\u2665", "Black Heart Suit", "Checks", ["heart", "love", "cards"], "&hearts;", false),
  sym("chk-club", "\u2663", "Black Club Suit", "Checks", ["club", "cards"], "&clubs;", false),

  // Greek Letters
  sym("grk-alpha", "\u03B1", "Greek Small Letter Alpha", "Greek", ["alpha"], "&alpha;", true),
  sym("grk-beta", "\u03B2", "Greek Small Letter Beta", "Greek", ["beta"], "&beta;", true),
  sym("grk-gamma", "\u03B3", "Greek Small Letter Gamma", "Greek", ["gamma"], "&gamma;", false),
  sym("grk-delta", "\u03B4", "Greek Small Letter Delta", "Greek", ["delta"], "&delta;", true),
  sym("grk-epsilon", "\u03B5", "Greek Small Letter Epsilon", "Greek", ["epsilon"], "&epsilon;", false),
  sym("grk-zeta", "\u03B6", "Greek Small Letter Zeta", "Greek", ["zeta"], "&zeta;", false),
  sym("grk-eta", "\u03B7", "Greek Small Letter Eta", "Greek", ["eta"], "&eta;", false),
  sym("grk-theta", "\u03B8", "Greek Small Letter Theta", "Greek", ["theta"], "&theta;", false),
  sym("grk-iota", "\u03B9", "Greek Small Letter Iota", "Greek", ["iota"], "&iota;", false),
  sym("grk-kappa", "\u03BA", "Greek Small Letter Kappa", "Greek", ["kappa"], "&kappa;", false),
  sym("grk-lambda", "\u03BB", "Greek Small Letter Lambda", "Greek", ["lambda"], "&lambda;", true),
  sym("grk-mu", "\u03BC", "Greek Small Letter Mu", "Greek", ["mu", "micro"], "&mu;", true),
  sym("grk-nu", "\u03BD", "Greek Small Letter Nu", "Greek", ["nu"], "&nu;", false),
  sym("grk-xi", "\u03BE", "Greek Small Letter Xi", "Greek", ["xi"], "&xi;", false),
  sym("grk-pi", "\u03C0", "Greek Small Letter Pi", "Greek", ["pi", "3.14"], "&pi;", true),
  sym("grk-rho", "\u03C1", "Greek Small Letter Rho", "Greek", ["rho"], "&rho;", false),
  sym("grk-sigma", "\u03C3", "Greek Small Letter Sigma", "Greek", ["sigma", "std"], "&sigma;", false),
  sym("grk-tau", "\u03C4", "Greek Small Letter Tau", "Greek", ["tau"], "&tau;", false),
  sym("grk-phi", "\u03C6", "Greek Small Letter Phi", "Greek", ["phi", "golden"], "&phi;", false),
  sym("grk-chi", "\u03C7", "Greek Small Letter Chi", "Greek", ["chi"], "&chi;", false),
  sym("grk-psi", "\u03C8", "Greek Small Letter Psi", "Greek", ["psi"], "&psi;", false),
  sym("grk-omega", "\u03C9", "Greek Small Letter Omega", "Greek", ["omega"], "&omega;", false),
  sym("grk-cap-gamma", "\u0393", "Greek Capital Letter Gamma", "Greek", ["Gamma"], "&Gamma;", false),
  sym("grk-cap-delta", "\u0394", "Greek Capital Letter Delta", "Greek", ["Delta", "diff"], "&Delta;", true),
  sym("grk-cap-theta", "\u0398", "Greek Capital Letter Theta", "Greek", ["Theta", "big o"], "&Theta;", false),
  sym("grk-cap-lambda", "\u039B", "Greek Capital Letter Lambda", "Greek", ["Lambda"], "&Lambda;", false),
  sym("grk-cap-pi", "\u03A0", "Greek Capital Letter Pi", "Greek", ["Pi"], "&Pi;", false),
  sym("grk-cap-sigma", "\u03A3", "Greek Capital Letter Sigma", "Greek", ["Sigma"], "&Sigma;", false),
  sym("grk-cap-phi", "\u03A6", "Greek Capital Letter Phi", "Greek", ["Phi"], "&Phi;", false),
  sym("grk-cap-omega", "\u03A9", "Greek Capital Letter Omega", "Greek", ["Omega", "ohm"], "&Omega;", true),

  // Fractions & Super/Subscripts
  sym("frc-half", "\u00BD", "Vulgar Fraction One Half", "Fractions", ["1/2", "half"], "&frac12;", true),
  sym("frc-third", "\u2153", "Vulgar Fraction One Third", "Fractions", ["1/3", "third"], "&frac13;", false),
  sym("frc-two-thirds", "\u2154", "Vulgar Fraction Two Thirds", "Fractions", ["2/3"], "&frac23;", false),
  sym("frc-quarter", "\u00BC", "Vulgar Fraction One Quarter", "Fractions", ["1/4", "quarter"], "&frac14;", false),
  sym("frc-three-quarters", "\u00BE", "Vulgar Fraction Three Quarters", "Fractions", ["3/4"], "&frac34;", false),
  sym("frc-fifth", "\u2155", "Vulgar Fraction One Fifth", "Fractions", ["1/5"], "&frac15;", false),
  sym("frc-eighth", "\u215B", "Vulgar Fraction One Eighth", "Fractions", ["1/8"], "&frac18;", false),
  sym("sup-0", "\u2070", "Superscript Zero", "Fractions", ["^0", "super 0"], undefined, false),
  sym("sup-1", "\u00B9", "Superscript One", "Fractions", ["^1", "super 1"], "&sup1;", false),
  sym("sup-2", "\u00B2", "Superscript Two", "Fractions", ["^2", "squared"], "&sup2;", true),
  sym("sup-3", "\u00B3", "Superscript Three", "Fractions", ["^3", "cubed"], "&sup3;", true),
  sym("sup-n", "\u207F", "Superscript Latin Small Letter N", "Fractions", ["^n", "super n"], undefined, false),
  sym("sub-0", "\u2080", "Subscript Zero", "Fractions", ["_0", "sub 0"], undefined, false),
  sym("sub-1", "\u2081", "Subscript One", "Fractions", ["_1", "sub 1"], undefined, false),
  sym("sub-2", "\u2082", "Subscript Two", "Fractions", ["_2", "sub 2"], undefined, false),

  // Box Drawing
  sym("box-h", "\u2500", "Box Drawings Light Horizontal", "Box", ["box", "line", "horizontal"], "&boxh;", false),
  sym("box-v", "\u2502", "Box Drawings Light Vertical", "Box", ["box", "line", "vertical"], "&boxv;", false),
  sym("box-dr", "\u250C", "Box Drawings Light Down and Right", "Box", ["box", "corner", "top left"], "&boxdr;", false),
  sym("box-dl", "\u2510", "Box Drawings Light Down and Left", "Box", ["box", "corner", "top right"], "&boxdl;", false),
  sym("box-ur", "\u2514", "Box Drawings Light Up and Right", "Box", ["box", "corner", "bottom left"], "&boxur;", false),
  sym("box-ul", "\u2518", "Box Drawings Light Up and Left", "Box", ["box", "corner", "bottom right"], "&boxul;", false),
  sym("box-vr", "\u251C", "Box Drawings Light Vertical and Right", "Box", ["box", "tee", "branch"], "&boxvr;", false),
  sym("box-vl", "\u2524", "Box Drawings Light Vertical and Left", "Box", ["box", "tee"], "&boxvl;", false),
  sym("box-dh", "\u252C", "Box Drawings Light Down and Horizontal", "Box", ["box", "tee"], "&boxhd;", false),
  sym("box-uh", "\u2534", "Box Drawings Light Up and Horizontal", "Box", ["box", "tee"], "&boxhu;", false),
  sym("box-vh", "\u253C", "Box Drawings Light Vertical and Horizontal", "Box", ["box", "cross"], "&boxvh;", false),
  sym("box-arc-dr", "\u256D", "Box Drawings Light Arc Down and Right", "Box", ["box", "rounded", "top left"], undefined, false),
  sym("box-arc-dl", "\u256E", "Box Drawings Light Arc Down and Left", "Box", ["box", "rounded", "top right"], undefined, false),
  sym("box-arc-ul", "\u256F", "Box Drawings Light Arc Up and Left", "Box", ["box", "rounded", "bottom right"], undefined, false),
  sym("box-arc-ur", "\u2570", "Box Drawings Light Arc Up and Right", "Box", ["box", "rounded", "bottom left"], undefined, false),
  sym("box-dbl-h", "\u2550", "Box Drawings Double Horizontal", "Box", ["box", "double"], "&boxH;", false),
  sym("box-dbl-v", "\u2551", "Box Drawings Double Vertical", "Box", ["box", "double"], "&boxV;", false),
];

const CODEPOINT_MAP = new Map<number, SymbolEntry>();
for (const entry of SYMBOLS) {
  CODEPOINT_MAP.set(entry.codePoint, entry);
}

/** Formats a Unicode scalar value as `U+XXXX` (minimum 4 uppercase hex digits). */
export function formatCodePoint(codePoint: number): string {
  return `U+${codePoint.toString(16).toUpperCase().padStart(4, "0")}`;
}

/** Formats an HTML entity (named when known, otherwise numeric hex `&#xXXXX;`). */
export function formatHtmlEntity(entry: Pick<SymbolEntry, "codePoint" | "htmlEntity">): string {
  return entry.htmlEntity ?? `&#x${entry.codePoint.toString(16).toUpperCase()};`;
}

/** Formats a JS escape sequence (`\uXXXX` for BMP or `\u{XXXXX}` for astral planes). */
export function formatJsEscape(codePoint: number): string {
  const hex = codePoint.toString(16).toUpperCase();
  return codePoint <= 0xffff ? `\\u${hex.padStart(4, "0")}` : `\\u{${hex}}`;
}

/** Parses `U+XX..XXXXXX`, `0xXX..XXXXXX`, or 4–6 hex digits into a valid Unicode scalar value (non-control, non-surrogate). */
export function parseCodePointQuery(rawQuery: string): number | undefined {
  const trimmed = rawQuery.trim();
  const match = /^(?:(u\+|0x)([0-9a-fA-F]{2,6})|([0-9a-fA-F]{4,6}))$/i.exec(trimmed);
  if (!match) {
    return undefined;
  }
  const hasPrefix = match[1] !== undefined;
  const hex = match[2] ?? match[3]!;
  const cp = Number.parseInt(hex, 16);
  if (!Number.isInteger(cp) || cp < 0x20 || cp > 0x10ffff) {
    return undefined;
  }
  if (cp >= 0xd800 && cp <= 0xdfff) {
    return undefined;
  }
  if (cp >= 0x7f && cp <= 0x9f) {
    return undefined;
  }
  // Without U+ or 0x prefix, require at least one hex letter or known symbol so numeric words like "2026" don't hijack text searches.
  if (!hasPrefix && !/[a-fA-F]/.test(hex) && !CODEPOINT_MAP.has(cp)) {
    return undefined;
  }
  return cp;
}

/** Searches the symbol catalogue and optional direct `U+XXXX` code-point lookup. */
export function searchSymbols(rawQuery: string, limit = 60): SymbolEntry[] {
  const trimmed = rawQuery.trim();
  if (trimmed.length === 0) {
    const popular = SYMBOLS.filter((s) => s.popular);
    const rest = SYMBOLS.filter((s) => !s.popular);
    return [...popular, ...rest].slice(0, limit);
  }

  const lower = trimmed.toLowerCase();
  const hasPrefix = /^(?:u\+|0x)/i.test(trimmed);
  const directCp = parseCodePointQuery(trimmed);

  const exactChar: SymbolEntry[] = [];
  const exactAlias: SymbolEntry[] = [];
  const prefixMatch: SymbolEntry[] = [];
  const substringMatch: SymbolEntry[] = [];

  for (const entry of SYMBOLS) {
    const nameLower = entry.name.toLowerCase();
    const catLower = entry.category.toLowerCase();
    const cpHex = entry.codePoint.toString(16).toLowerCase();
    const uPlus = `u+${cpHex.padStart(4, "0")}`;

    if (entry.char === trimmed || (directCp !== undefined && entry.codePoint === directCp)) {
      exactChar.push(entry);
      continue;
    }
    if (
      uPlus === lower ||
      nameLower === lower ||
      entry.aliases.some((a) => a.toLowerCase() === lower)
    ) {
      exactAlias.push(entry);
      continue;
    }
    if (
      catLower === lower ||
      nameLower.startsWith(lower) ||
      catLower.startsWith(lower) ||
      entry.aliases.some((a) => a.toLowerCase().startsWith(lower))
    ) {
      prefixMatch.push(entry);
      continue;
    }
    if (
      nameLower.includes(lower) ||
      uPlus.includes(lower) ||
      entry.aliases.some((a) => a.toLowerCase().includes(lower))
    ) {
      substringMatch.push(entry);
    }
  }

  const combined = [...exactChar, ...exactAlias, ...prefixMatch, ...substringMatch];

  if (hasPrefix && directCp !== undefined && !CODEPOINT_MAP.has(directCp)) {
    const dynamicChar = String.fromCodePoint(directCp);
    combined.unshift({
      id: `cp-${directCp.toString(16).toLowerCase()}`,
      char: dynamicChar,
      codePoint: directCp,
      name: `Unicode Character ${formatCodePoint(directCp)}`,
      category: "Punctuation",
      aliases: [formatCodePoint(directCp)],
    });
  }

  return combined.slice(0, limit);
}
