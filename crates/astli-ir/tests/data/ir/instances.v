// no top
// 20:10: this `assign` is not lowered
// 19:3: this `gate` is not lowered
// 14:9: what `a` of `u_position` is connected to is not lowered
// 14:9: what `b` of `u_position` is connected to is not lowered
// 14:9: what `y` of `u_position` is connected to is not lowered
// 14:9: what `p` of `u_position` is connected to is not lowered
// 15:9: what `a` of `u_name` is connected to is not lowered
// 15:9: what `b` of `u_name` is connected to is not lowered
// 15:9: what `y` of `u_name` is connected to is not lowered
// 16:9: what `a` of `u_star` is connected to is not lowered
// 16:9: what `b` of `u_star` is connected to is not lowered
// 16:9: what `y` of `u_star` is connected to is not lowered
// 16:9: what `p` of `u_star` is connected to is not lowered
// 17:9: what `a` of `u_array` is connected to is not lowered
// 17:9: what `b` of `u_array` is connected to is not lowered
// 17:9: what `y` of `u_array` is connected to is not lowered
// 17:9: what `p` of `u_array` is connected to is not lowered
// 18:11: what `missing` is, is not known
// 23:16: what `a` of `u_bound` is connected to is not lowered

module child (
  input wire a,
  input wire [3:0] b,
  output wire [3:0] y,
  inout wire p
);
endmodule

module bound (
  input wire a
);
endmodule
