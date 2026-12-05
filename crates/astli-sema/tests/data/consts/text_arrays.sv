// A string literal written to an unpacked array of bytes fills it from its
// left: a character an element, the last characters dropped where the
// array is shorter, zeros after them where it is longer, and as many
// elements as characters in a dynamic array.
package p;
  localparam byte Longer [0:3] = "abc";
  localparam byte Shorter [1:0] = "abc";
  localparam bit [7:0] Exact [3] = "abc";
  localparam byte First = Longer[0];
  localparam bit [7:0] Dynamic [] = "xy";
endpackage
