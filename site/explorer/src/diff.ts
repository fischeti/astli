// A line diff, for what the formatter changed: the longest common
// subsequence of lines, which is quadratic, and so given up on past a
// size where the page would stall.

export interface Line {
  /// `" "` unchanged, `"-"` only in the input, `"+"` only in the output.
  sign: " " | "-" | "+";
  text: string;
  /// Which line it is of the input, or for `"+"` of the output, from 0.
  line: number;
}

/// Lines times lines past which no diff is attempted.
const LIMIT = 4_000_000;

/// The lines of `before` and `after` in order, each marked; null when the
/// two are too long to compare.
export function diff(before: string, after: string): Line[] | null {
  const a = before.split("\n");
  const b = after.split("\n");
  if (a.length * b.length > LIMIT) {
    return null;
  }
  // `common[i][j]`: the longest common subsequence of `a[i..]` and `b[j..]`.
  const width = b.length + 1;
  const common = new Uint32Array((a.length + 1) * width);
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      common[i * width + j] =
        a[i] === b[j]
          ? common[(i + 1) * width + j + 1] + 1
          : Math.max(common[(i + 1) * width + j], common[i * width + j + 1]);
    }
  }
  const lines: Line[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (i < a.length && j < b.length && a[i] === b[j]) {
      lines.push({ sign: " ", text: a[i], line: i });
      i++;
      j++;
    } else if (i < a.length && (j === b.length || common[(i + 1) * width + j] >= common[i * width + j + 1])) {
      // A line removed before the one that replaces it, as a diff reads.
      lines.push({ sign: "-", text: a[i], line: i });
      i++;
    } else {
      lines.push({ sign: "+", text: b[j], line: j });
      j++;
    }
  }
  return lines;
}
