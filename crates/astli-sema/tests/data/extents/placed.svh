always_ff @(posedge clk) begin
  q[3] <= x;
end
leaf u_header (
    .a(x),
    .q(y)
);
