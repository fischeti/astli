// `$unit::` scopes a type as a package's name does.
typedef int unit_t;
module m (input $unit::unit_t p);
  $unit::unit_t v;
  typedef $unit::unit_t t;
  initial begin
    $unit::unit_t w [2];
  end
endmodule
