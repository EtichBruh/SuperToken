mod ids;
use ids::*;

fn checkout(customer: CustomerId, order: OrderId) -> (u64, u64) {
    (customer.get(), order.get())
}

macro_rules! check_id {
    ($test:ident, $ty:ty) => {
        #[test]
        fn $test() {
            assert_eq!(<$ty>::new(0), None);
            for n in [1, 42, u64::MAX] {
                let id = <$ty>::new(n).unwrap();
                assert_eq!(id.get(), n);
                assert_eq!(id.to_string(), n.to_string());
                assert_eq!(n.to_string().parse::<$ty>(), Ok(id));
            }
            for bad in ["0", "-1", "", "abc", "18446744073709551616"] {
                assert!(bad.parse::<$ty>().is_err(), "{bad}");
            }
        }
    };
}

check_id!(customer, CustomerId);
check_id!(order, OrderId);
check_id!(product, ProductId);
check_id!(shipment, ShipmentId);

#[test]
fn places_order() {
    let customer = CustomerId::new(7).unwrap();
    let order = OrderId::new(42).unwrap();
    assert_eq!(checkout(customer, order), (7, 42));
}

// Compile a second time with --cfg swapped. This call must be a type error.
#[cfg(swapped)]
fn wrong_order(customer: CustomerId, order: OrderId) {
    checkout(order, customer);
}
